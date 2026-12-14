const newProfile = el("create");
const ports = el("ports");
const syncForm = el("destination");
const tabList = document.querySelector(".settings-tabs");
const tabs = [...tabList.querySelectorAll('[role="tab"]')];
let busy = false;
let desktopClient = false;
let savedForm = "";
let pending;

function selectTab(selected) {
  if (selected.getAttribute("aria-selected") === "true") return;
  for (const tab of tabs) {
    const active = tab === selected;
    tab.setAttribute("aria-selected", String(active));
    tab.tabIndex = active ? 0 : -1;
    el(tab.getAttribute("aria-controls")).hidden = !active;
  }
  window.scrollTo(0, 0);
}
for (const tab of tabs) tab.onclick = () => selectTab(tab);
tabList.onkeydown = (event) => {
  const index = tabs.indexOf(event.target);
  const next = {
    ArrowLeft: (index - 1 + tabs.length) % tabs.length,
    ArrowRight: (index + 1) % tabs.length,
    Home: 0,
    End: tabs.length - 1,
  }[event.key];
  if (next === undefined) return;
  event.preventDefault();
  selectTab(tabs[next]);
  tabs[next].focus();
};

function showHealth(state) {
  const text = state.running ? (state.tun ? "TUN 已连接" : "Mihomo 运行中") : "Mihomo 未运行";
  if (el("health-text").textContent !== text) el("health-text").textContent = text;
  el("health").dataset.state = state.running ? "running" : "stopped";
  el("panel").hidden = !state.running;
}

function render(state, fillPorts = false) {
  desktopClient = state.desktop;
  el("panel").href = state.panel;
  showHealth(state);
  el("endpoint").textContent = `127.0.0.1:${state.port}`;
  el("port-source").textContent = state.proxyFromYaml ? "来自已启用的 YAML" : "代理端口已自动分配";
  el("update-core").hidden = !state.desktop;
  el("android-update").hidden = state.desktop;
  el("startup").textContent = state.startError || "";
  el("startup").hidden = !state.startError;
  el("listening").textContent = `当前设置页 ${state.settingsPort} · 控制器 ${state.controllerPort}`;
  if (fillPorts) {
    ports.elements.settings.value = state.ports.settings ?? "";
    ports.elements.controller.value = state.ports.controller ?? "";
  }
  el("empty").hidden = state.profiles.length > 0;
  el("profiles").replaceChildren(...state.profiles.map((profile) => profileRow(profile, state.running)));
}

function profileRow(profile, running) {
  const row = document.createElement("li");
  row.className = "profile";
  row.dataset.active = String(profile.active);
  const info = document.createElement("div");
  const name = document.createElement("strong");
  name.textContent = profile.name;
  const meta = document.createElement("span");
  const source = profile.remote ? "订阅" : "本地";
  const status = profile.draft ? "已启用 · 有待启用的修改" : "已启用";
  meta.textContent = profile.active ? `${source} · ${status}` : source;
  info.append(name, meta);
  const actions = document.createElement("div");
  actions.className = "actions";
  const edit = document.createElement("a");
  edit.className = "button secondary";
  edit.textContent = "编辑";
  edit.href = `/editor?id=${encodeURIComponent(profile.id)}#${access}`;
  edit.onclick = (event) => {
    if (busy) { event.preventDefault(); return; }
    if (!desktopClient || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const popup = window.open("", "_blank", "popup,width=1120,height=800");
    if (!popup) return;
    event.preventDefault();
    popup.opener = null;
    const url = new URL(edit.href);
    url.searchParams.set("popup", "1");
    popup.location.replace(url.href);
  };
  actions.append(edit);
  for (const [action, label, message] of [
    ...(profile.remote ? [["refresh", "刷新", "订阅已刷新"]] : []),
    ...(!profile.active ? [["delete", "删除", "配置已删除"]] : []),
    ...(!profile.active || profile.draft || !running ? [["activate", "启用", "配置已启用"]] : []),
  ]) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = action === "activate" ? "" : "secondary";
    button.textContent = label;
    button.onclick = () => {
      if (busy || (action === "delete" && !confirm(`删除「${profile.name}」？`))) return;
      if (action === "refresh" && profile.draft && !confirm(`用订阅内容覆盖「${profile.name}」中待启用的修改？`)) return;
      run(`profile-${action}`, { id: profile.id }, message);
    };
    actions.append(button);
  }
  row.append(info, actions);
  return row;
}

async function run(action, payload = {}, message = "", after) {
  if (busy) return;
  busy = true;
  const buttons = [...document.querySelectorAll("main button:not(:disabled)")];
  buttons.forEach((button) => { button.disabled = true; });
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), action.startsWith("update-") ? 240000 : 150000);
  if (action !== "state") {
    notify("正在处理…");
    clearTimeout(toastTimer);
  }
  try {
    const data = typeof payload === "function" ? await payload() : payload;
    const result = await api(action, data, controller.signal);
    if (result.conflict) {
      pending = { action, confirm: result.revision };
      el("conflict").querySelector("p").textContent = result.conflict;
      el("confirm-sync").textContent = action === "sync-upload" ? "确认覆盖远端" : "确认应用远端";
      el("conflict").hidden = false;
      el("sync-status").textContent = "";
      notify("");
      return;
    }
    if (action === "sync-pull") render(await api("state", {}, controller.signal));
    if (!action.startsWith("sync-")) render(result, action === "state" || action === "ports-save");
    if (action.startsWith("sync-")) el("sync-status").textContent = message;
    after?.();
    notify(action.startsWith("sync-") ? "" : message);
  } catch (error) {
    notify(errorMessage(error), true);
  } finally {
    clearTimeout(timeout);
    buttons.forEach((button) => { button.disabled = false; });
    busy = false;
  }
}

function setCreate(open) {
  newProfile.hidden = !open;
  el("new").setAttribute("aria-expanded", String(open));
  if (open) el("name").focus();
  if (!open) requestAnimationFrame(() => el("new").focus());
}
function showSource() {
  const local = newProfile.elements.source.value === "local";
  el("local-field").hidden = !local;
  el("subscription-field").hidden = local;
  newProfile.elements.file.disabled = !local;
  newProfile.elements.url.disabled = local;
}
el("new").onclick = () => setCreate(newProfile.hidden);
el("cancel-create").onclick = () => setCreate(false);
el("source").onchange = showSource;
el("file").onchange = () => {
  const file = el("file").files[0];
  if (file && !el("name").value) el("name").value = file.name.replace(/\.ya?ml$/i, "").slice(0, 100);
};
newProfile.onsubmit = (event) => {
  event.preventDefault();
  const data = new FormData(newProfile);
  run("profile-create", async () => {
    const name = data.get("name");
    const source = data.get("source");
    if (source === "subscription") return { name, source, url: data.get("url") };
    const file = data.get("file");
    if (file.size > 4194304) throw new Error("配置文件超过 4 MiB");
    return { name, source, yaml: await file.text() };
  }, "配置已保存", () => {
    newProfile.reset();
    showSource();
    setCreate(false);
  });
};
ports.onsubmit = (event) => {
  event.preventDefault();
  const port = (input) => input.value ? input.valueAsNumber : null;
  run("ports-save", { settings: port(ports.elements.settings), controller: port(ports.elements.controller) }, "端口已保存，重启 Relay 后生效");
};
for (const action of ["update-ui", "update-core"]) {
  el(action).onclick = () => run(action, {}, "组件已更新");
}

function formData() {
  const values = Object.fromEntries(new FormData(syncForm));
  return { region: "", bucket: "", key: "", ...values };
}
function formIdentity() {
  return JSON.stringify({ ...formData(), secret: "" });
}
function selectProvider() {
  const s3 = syncForm.elements.provider.value === "s3";
  el("s3-fields").hidden = !s3;
  el("s3-fields").querySelectorAll("input").forEach((input) => { input.disabled = !s3; });
  el("endpoint-label").textContent = s3 ? "S3 服务地址" : "WebDAV 文件地址（含文件名）";
  el("account-label").textContent = s3 ? "Access Key ID" : "用户名";
  el("secret-label").textContent = s3 ? "Secret Access Key" : "密码或应用密码";
}
function cancelConflict() {
  pending = null;
  el("conflict").hidden = true;
}
syncForm.elements.provider.onchange = selectProvider;
syncForm.oninput = cancelConflict;
syncForm.onsubmit = (event) => {
  event.preventDefault();
  cancelConflict();
  run("sync-configure", formData(), "同步设置已保存", () => {
    savedForm = formIdentity();
    syncForm.elements.secret.value = "";
    syncForm.elements.secret.placeholder = "已保存，留空保留";
  });
};
const syncMessages = { test: "连接成功", upload: "已上传启用的配置", pull: "远端配置已应用" };
function syncAction(operation, confirm) {
  cancelConflict();
  if (formIdentity() !== savedForm || syncForm.elements.secret.value) {
    el("sync-status").textContent = "请先保存同步设置";
    return;
  }
  run(`sync-${operation}`, { confirm }, syncMessages[operation]);
}
el("sync-actions").onclick = (event) => {
  const operation = event.target.dataset.operation;
  if (operation) syncAction(operation);
};
el("confirm-sync").onclick = () => syncAction(pending.action.slice(5), pending.confirm);
el("cancel-sync").onclick = cancelConflict;

async function initialize() {
  await run("state");
  try {
    const settings = await api("sync-settings");
    for (const [key, value] of Object.entries(settings.destination || {})) syncForm.elements[key].value = value;
    if (settings.hasSecret) syncForm.elements.secret.placeholder = "已保存，留空保留";
    selectProvider();
    if (settings.destination) savedForm = formIdentity();
  } catch (error) {
    el("sync-status").textContent = errorMessage(error);
  }
}
initialize();
async function refreshProfiles() {
  if (busy) return;
  try {
    const state = await api("state");
    if (!busy) render(state);
  } catch (error) {
    notify(errorMessage(error), true);
  }
}
window.addEventListener("focus", refreshProfiles);
window.addEventListener("pageshow", (event) => { if (event.persisted) refreshProfiles(); });
window.addEventListener("storage", (event) => { if (event.key === "relay-profile-edit") refreshProfiles(); });
let healthRequest = false;
setInterval(async () => {
  if (busy || healthRequest || document.hidden || !el("panel").hasAttribute("href")) return;
  healthRequest = true;
  try {
    showHealth(await api("health"));
  } catch (error) {
    if (error.cause instanceof TypeError) showHealth({ running: false });
  } finally {
    healthRequest = false;
  }
}, 3000);
