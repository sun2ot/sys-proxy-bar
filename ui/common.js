const el = (id) => document.getElementById(id);
const access = location.hash.slice(1) || sessionStorage.getItem("access");
if (location.hash) {
  sessionStorage.setItem("access", access);
  history.replaceState(null, "", location.pathname + location.search);
}

async function api(action, payload = {}, signal) {
  let response;
  try {
    response = await fetch(`/api/${action}`, {
      method: "POST",
      headers: { Authorization: `Bearer ${access}`, "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal,
    });
  } catch (error) {
    if (error instanceof TypeError) {
      throw new Error("设置服务连接中断，请从 Relay 重新打开设置页。", { cause: error });
    }
    throw error;
  }
  if (response.status === 404) throw new Error("请从 Relay 重新打开设置页。");
  const result = await response.json();
  if (!response.ok) throw new Error(result.error);
  return result;
}

let toastTimer;
function notify(message, error = false) {
  clearTimeout(toastTimer);
  const notice = el("notice");
  notice.textContent = message;
  notice.classList.toggle("error", error);
  notice.hidden = !message;
  if (message && !error) toastTimer = setTimeout(() => { notice.hidden = true; }, 3600);
}

function errorMessage(error) {
  if (error.name === "AbortError") return "操作超时，请检查网络后重试。";
  return error.message;
}
