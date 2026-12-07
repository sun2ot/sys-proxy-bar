const params = new URLSearchParams(location.search);
const id = params.get("id");
const saveButton = el("save");
const searchButton = el("search");
const editorStatus = el("editor-status");
let editor;
let profile;
let saving = false;
let dirty = false;

function confirmExit(event) {
  event.preventDefault();
  event.returnValue = true;
}
function updateState() {
  const changed = editor.isDirty();
  if (changed && !dirty) window.addEventListener("beforeunload", confirmExit);
  if (!changed && dirty) window.removeEventListener("beforeunload", confirmExit);
  dirty = changed;
  saveButton.disabled = saving || !dirty;
  editorStatus.textContent = saving ? "正在保存…" : dirty ? "有未保存的修改" : "保存后可在配置列表启用";
}
async function save() {
  if (saving || !dirty) return;
  saving = true;
  editor.readOnly(true);
  updateState();
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 15000);
  try {
    profile = await api("profile-save", { id, revision: profile.revision, yaml: editor.value() }, controller.signal);
    editor.markSaved();
    localStorage.setItem("relay-profile-edit", profile.revision);
    notify("配置已保存");
  } catch (error) {
    notify(errorMessage(error), true);
  } finally {
    clearTimeout(timeout);
    saving = false;
    editor.readOnly(false);
    updateState();
  }
}
el("back").href = `/#${access}`;
if (params.has("popup")) {
  el("back").onclick = (event) => {
    event.preventDefault();
    window.close();
  };
}
saveButton.onclick = save;
searchButton.onclick = () => editor.search(false);
el("fold").onclick = () => editor.fold();
el("unfold").onclick = () => editor.unfold();
document.addEventListener("keydown", (event) => {
  if (!editor || event.isComposing) return;
  const key = event.key.toLowerCase();
  if (key === "escape" && editor.closeSearch()) {
    event.preventDefault();
    return;
  }
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || !["f", "h", "s"].includes(key)) return;
  event.preventDefault();
  event.stopPropagation();
  if (key === "s") { save(); return; }
  editor.search(key === "h");
}, true);

async function openEditor() {
  try {
    profile = await api("profile-read", { id });
    el("title").textContent = profile.name;
    document.title = `${profile.name} · Relay`;
    editor = RelayEditor.mount(el("yaml"), profile.yaml, updateState,
      (open) => searchButton.setAttribute("aria-expanded", String(open)));
    for (const key of ["search", "fold", "unfold"]) el(key).disabled = false;
    updateState();
  } catch (error) {
    notify(errorMessage(error), true);
  }
}
openEditor();
