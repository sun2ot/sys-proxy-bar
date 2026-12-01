const el = (id) => document.getElementById(id);
const token = location.hash.slice(1) || sessionStorage.getItem("access");
if (location.hash) {
  sessionStorage.setItem("access", token);
  history.replaceState(null, "", location.pathname);
}
let busy = false;
async function run(action, payload = {}, message = "") {
  if (busy) return;
  busy = true;
  const buttons = document.querySelectorAll("button, input, textarea");
  buttons.forEach((item) => (item.disabled = true));
  const notice = el("notice");
  notice.className = "";
  notice.textContent = "正在处理…";
  notice.hidden = action === "state";
  try {
    const response = await fetch(`/api/${action}`, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${token}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(payload),
    });
    if (response.status === 404) throw new Error("请从客户端重新打开设置。");
    const state = await response.json();
    if (!response.ok) throw new Error(state.error);
    el("health").textContent = state.running
      ? state.tun
        ? "TUN 已连接"
        : "Mihomo 运行中"
      : "Mihomo 已停止";
    el("endpoint").textContent = `127.0.0.1:${state.port}`;
    el("panel").href = state.panel;
    el("panel").hidden = !state.running;
    el("update-core").hidden = !state.windows;
    if (["state", "subscribe", "save"].includes(action)) {
      el("yaml").value = state.yaml;
      el("url").value = state.subscription;
    }
    notice.textContent = message;
    notice.hidden = !message;
  } catch (error) {
    notice.textContent = error.message;
    notice.className = "error";
    notice.hidden = false;
  } finally {
    buttons.forEach((item) => (item.disabled = false));
    busy = false;
  }
}
el("subscription").onsubmit = (event) => {
  event.preventDefault();
  run("subscribe", { url: el("url").value }, "订阅已应用");
};
el("file").onchange = async (event) => {
  const file = event.target.files[0];
  if (file) el("yaml").value = await file.text();
};
el("save").onclick = () =>
  run("save", { yaml: el("yaml").value }, "配置已应用");
for (const action of ["update-ui", "update-core"]) {
  el(action).onclick = () => run(action, {}, "更新完成");
}
run("state");
