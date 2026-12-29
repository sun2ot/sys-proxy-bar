//! Profile-local rule overlays. The downloaded profile remains untouched.
use crate::{profiles::YAML_LIMIT, Engine, NetworkSettings};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use serde_yaml::{Mapping, Value as Yaml};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct RuleOverride {
    pub(crate) prepend: Vec<String>,
    pub(crate) append: Vec<String>,
    pub(crate) delete: Vec<String>,
    pub(crate) replace: BTreeMap<String, String>,
}

impl RuleOverride {
    fn resolved(&self, original: &[String]) -> Vec<String> {
        let mut rules = self.prepend.clone();
        let mut inherited: Vec<_> = original
            .iter()
            .filter(|rule| !self.delete.contains(rule))
            .map(|rule| self.replace.get(rule).unwrap_or(rule).clone())
            .collect();
        // Append before a catch-all instead of silently creating unreachable rules.
        let fallback = inherited.iter().position(|rule| {
            rule.split(',')
                .next()
                .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("MATCH"))
        });
        if let Some(index) = fallback {
            inherited.splice(index..index, self.append.clone());
            rules.extend(inherited);
            return rules;
        }
        rules.extend(inherited);
        rules.extend(self.append.clone());
        rules
    }

    pub(crate) fn apply(&self, rendered: String) -> Result<String> {
        if self == &Self::default() {
            return Ok(rendered);
        }
        let mut doc: Mapping = serde_yaml::from_str(&rendered)?;
        let original = original_rules(&doc)?;
        doc.insert(
            "rules".into(),
            serde_yaml::to_value(self.resolved(&original))?,
        );
        Ok(serde_yaml::to_string(&doc)?)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            serde_json::to_vec(self)?.len() <= YAML_LIMIT,
            "规则覆写超过 4 MiB"
        );
        for rule in self
            .prepend
            .iter()
            .chain(&self.append)
            .chain(&self.delete)
            .chain(self.replace.keys())
            .chain(self.replace.values())
        {
            ensure!(
                !rule.trim().is_empty() && !rule.contains(['\r', '\n']) && rule.len() <= 16384,
                "规则格式无效"
            );
        }
        Ok(())
    }
}

fn original_rules(doc: &Mapping) -> Result<Vec<String>> {
    doc.get("rules")
        .map(|value| serde_yaml::from_value(value.clone()).context("rules 应为规则列表"))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn names(doc: &Mapping, key: &str) -> Vec<String> {
    doc.get(key)
        .and_then(Yaml::as_mapping)
        .into_iter()
        .flat_map(|values| values.keys().filter_map(Yaml::as_str).map(str::to_owned))
        .collect()
}

impl Engine {
    pub(crate) fn rules_read(&mut self) -> Result<Value> {
        let Some(profile) = self.profiles.active.as_ref() else {
            return Ok(
                json!({"id":null,"revision":"","original":[],"effective":[],"overlay":RuleOverride::default(),"policies":["DIRECT","REJECT","REJECT-DROP","PASS"],"ruleSets":[],"subRules":[],"providers":[],"configured":false}),
            );
        };
        // The base render synthesizes the default rule for node-only profiles,
        // without requiring a running core or using its stripped controller data.
        let rendered = crate::config::render_with_network(
            &profile.yaml,
            self.controller,
            self.port,
            &self.secret,
            self.tun,
            self.fd,
            self.mode_override.as_deref(),
            &NetworkSettings::load(&self.dir)?,
        )?;
        let doc: Mapping = serde_yaml::from_str(&rendered)?;
        let original = original_rules(&doc)?;
        let overlay = profile.rules_override.clone();
        let effective = overlay.resolved(&original);
        let mut policies = BTreeSet::from([
            "DIRECT".to_owned(),
            "REJECT".to_owned(),
            "REJECT-DROP".to_owned(),
            "PASS".to_owned(),
        ]);
        for key in ["proxy-groups", "proxies"] {
            policies.extend(
                doc.get(key)
                    .and_then(Yaml::as_sequence)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry["name"].as_str())
                    .map(str::to_owned),
            );
        }
        let id = profile.id;
        let revision = format!(
            "{}:{}",
            profile.revision,
            profile
                .rules_revision
                .map(|id| id.to_string())
                .unwrap_or_default()
        );
        let rule_sets = names(&doc, "rule-providers");
        let sub_rules = names(&doc, "sub-rules");
        // Rule metadata is supplied by the authenticated official controller;
        // if it is unavailable we still allow inspection of the source rules.
        let providers = self.rule_providers();
        let (providers, provider_error) = match providers {
            Ok(providers) => (providers, None),
            Err(error) => (vec![], Some(format!("{error:#}"))),
        };
        Ok(
            json!({"configured":true,"id":id,"revision":revision,"original":original,
            "effective":effective,"overlay":overlay,"policies":policies,"ruleSets":rule_sets,"subRules":sub_rules,
            "providers":providers,"providerError":provider_error}),
        )
    }

    pub(crate) fn rules_save(&mut self, body: Value) -> Result<Value> {
        let mut next = self.profiles.clone();
        let active = next.active.as_mut().context("请先选择配置")?;
        let revision = format!(
            "{}:{}",
            active.revision,
            active
                .rules_revision
                .map(|id| id.to_string())
                .unwrap_or_default()
        );
        ensure!(
            body["id"].as_str() == Some(active.id.to_string().as_str())
                && body["revision"].as_str() == Some(revision.as_str()),
            "配置或规则已改变，请重新打开规则页"
        );
        let overlay: RuleOverride =
            serde_json::from_value(body["overlay"].clone()).context("规则覆写格式无效")?;
        overlay.validate()?;
        active.rules_override = overlay.clone();
        active.rules_revision = Some(Uuid::new_v4());
        let item = next
            .items
            .iter_mut()
            .find(|item| item.id == active.id)
            .context("找不到这份配置")?;
        item.rules_override = overlay;
        item.rules_revision = active.rules_revision;
        // The active profile and any pending raw draft stay distinct. The normal
        // activation path validates and rolls back the live core before saving.
        self.activate_with_mode(next, self.mode_override.clone())?;
        self.rules_read()
    }

    fn rule_providers(&mut self) -> Result<Vec<Value>> {
        self.ensure_preview()?;
        let value: Value = self.api("GET", "/providers/rules").call()?.into_json()?;
        let providers = value["providers"].as_object().context("无法读取规则集")?;
        Ok(providers.iter().map(|(name,provider)| json!({
            "name":name, "behavior":provider["behavior"], "format":provider["format"],
            "vehicleType":provider["vehicleType"],"ruleCount":provider["ruleCount"],"updatedAt":provider["updatedAt"],
        })).collect())
    }

    pub(crate) fn rules_provider_update(&mut self, name: Option<&str>) -> Result<Value> {
        ensure!(self.configured(), "请先选择配置");
        let providers = self.rule_providers()?;
        let all_names = providers
            .iter()
            .filter_map(|provider| provider["name"].as_str())
            .collect::<Vec<_>>();
        let names = match name {
            Some(name) => {
                ensure!(all_names.contains(&name), "规则集不存在");
                vec![name]
            }
            None => all_names,
        };
        self.cancel_deferred();
        let mut results = Vec::with_capacity(names.len());
        // Batch requests to the actual Mihomo provider endpoints. Failure of
        // one provider does not disguise successful or unsuccessful siblings.
        for batch in names.chunks(8) {
            ensure!(
                !self
                    .deferred_closed
                    .load(std::sync::atomic::Ordering::Acquire),
                "客户端正在退出"
            );
            let requests = batch
                .iter()
                .map(|name| {
                    let segment = crate::native::route_segment(name)?;
                    Ok((
                        *name,
                        self.api("PUT", &format!("/providers/rules/{segment}"))
                            .timeout(Duration::from_secs(25)),
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            std::thread::scope(|scope| {
                let workers = requests
                    .into_iter()
                    .map(|(name, request)| (name, scope.spawn(move || request.call().map(|_| ()))))
                    .collect::<Vec<_>>();
                for (name, worker) in workers {
                    let result = worker.join().expect("rule update worker panicked");
                    results.push(match result {
                        Ok(()) => json!({"name":name,"ok":true}),
                        Err(error) => {
                            json!({"name":name,"ok":false,"error":format!("更新失败：{error}")})
                        }
                    });
                }
            });
        }
        Ok(json!({"results":results,"providers":self.rule_providers()?}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlays_keep_terminal_fallback_and_subscription_changes() {
        let base = vec!["DOMAIN,old.invalid,DIRECT".into(), "MATCH,DIRECT".into()];
        let overlay = RuleOverride {
            prepend: vec!["DOMAIN,first.invalid,REJECT".into()],
            append: vec!["DOMAIN,later.invalid,DIRECT".into()],
            replace: BTreeMap::from([(
                "DOMAIN,old.invalid,DIRECT".into(),
                "DOMAIN,old.invalid,REJECT".into(),
            )]),
            ..Default::default()
        };
        assert_eq!(
            overlay.resolved(&base),
            [
                "DOMAIN,first.invalid,REJECT",
                "DOMAIN,old.invalid,REJECT",
                "DOMAIN,later.invalid,DIRECT",
                "MATCH,DIRECT"
            ]
        );
        let new_base = vec!["DOMAIN,new.invalid,DIRECT".into(), "MATCH,DIRECT".into()];
        assert_eq!(
            overlay.resolved(&new_base),
            [
                "DOMAIN,first.invalid,REJECT",
                "DOMAIN,new.invalid,DIRECT",
                "DOMAIN,later.invalid,DIRECT",
                "MATCH,DIRECT"
            ]
        );
    }
}
