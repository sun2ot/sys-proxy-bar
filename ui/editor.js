import { basicSetup } from "codemirror";
import { yaml } from "@codemirror/lang-yaml";
import { EditorState, Compartment } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import {
  SearchQuery, closeSearchPanel, findNext, findPrevious, getSearchQuery,
  openSearchPanel, replaceAll, replaceNext, search, searchPanelOpen, setSearchQuery,
} from "@codemirror/search";
import { foldAll, unfoldAll } from "@codemirror/language";

function createSearchPanel(view) {
  const dom = document.getElementById("search-template").content.firstElementChild.cloneNode(true);
  const field = dom.querySelector("[main-field]");
  const replacement = dom.querySelector("[name=replace]");
  const replaceRow = dom.querySelector(".replace-row");
  const status = dom.querySelector(".find-status");
  const buttons = Object.fromEntries([...dom.querySelectorAll("button")].map((button) => [button.dataset.action, button]));
  const pressed = (button) => button.getAttribute("aria-pressed") === "true";
  let lastQuery = getSearchQuery(view.state);

  function setStatus(text) {
    status.textContent = text;
    status.hidden = !text;
  }
  function showQuery(query) {
    lastQuery = query;
    if (field.value !== query.search) field.value = query.search;
    if (replacement.value !== query.replace) replacement.value = query.replace;
    buttons.case.setAttribute("aria-pressed", String(query.caseSensitive));
    buttons.regex.setAttribute("aria-pressed", String(query.regexp));
    const invalid = !!query.search && !query.valid;
    field.setAttribute("aria-invalid", String(invalid));
    setStatus(invalid ? "正则表达式无效" : "");
  }
  function commit() {
    const query = new SearchQuery({
      search: field.value,
      replace: replacement.value,
      caseSensitive: pressed(buttons.case),
      regexp: pressed(buttons.regex),
    });
    view.dispatch({ effects: setSearchQuery.of(query) });
  }
  function toggleReplace(open) {
    replaceRow.hidden = !open;
    buttons.toggle.setAttribute("aria-expanded", String(open));
    buttons.toggle.setAttribute("aria-label", open ? "收起替换" : "展开替换");
    buttons.toggle.title = open ? "收起替换" : "展开替换 (Ctrl+H)";
  }
  const commands = { prev: findPrevious, next: findNext, replace: replaceNext, all: replaceAll };
  function run(action) {
    if (!lastQuery.valid) { field.focus(); return; }
    setStatus(commands[action](view) ? "" : "没有匹配项");
  }
  dom.addEventListener("click", (event) => {
    const action = event.target.closest("button")?.dataset.action;
    if (action === "close") closeSearchPanel(view);
    if (action === "toggle") toggleReplace(replaceRow.hidden);
    if (action === "case" || action === "regex") {
      const button = buttons[action];
      button.setAttribute("aria-pressed", String(!pressed(button)));
      commit();
      field.focus();
    }
    if (action in commands) run(action);
  });
  dom.addEventListener("input", commit);
  dom.addEventListener("keydown", (event) => {
    if (event.isComposing || event.key !== "Enter") return;
    if (event.target !== field && event.target !== replacement) return;
    event.preventDefault();
    run(event.target === replacement ? "replace" : event.shiftKey ? "prev" : "next");
  });
  showQuery(lastQuery);
  return {
    dom,
    top: true,
    mount() { field.select(); },
    update() {
      const query = getSearchQuery(view.state);
      if (query !== lastQuery) showQuery(query);
    },
  };
}

export function mount(parent, doc, onChange, onSearch) {
  const lock = new Compartment();
  const view = new EditorView({
    parent,
    doc,
    extensions: [
      basicSetup,
      yaml(),
      search({ createPanel: createSearchPanel, scrollToMatch: (range) => EditorView.scrollIntoView(range, { y: "center" }) }),
      doc.includes("\r\n") && !/(^|[^\r])\n/.test(doc) ? EditorState.lineSeparator.of("\r\n") : [],
      lock.of([]),
      EditorView.cspNonce.of(document.querySelector('meta[name="editor-style"]').content),
      EditorView.contentAttributes.of({ "aria-label": "Mihomo YAML", spellcheck: "false" }),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) onChange();
        const open = searchPanelOpen(update.state);
        if (open !== searchPanelOpen(update.startState)) onSearch(open);
      }),
      EditorState.phrases.of({ "Fold line": "折叠", "Unfold line": "展开" }),
    ],
  });
  let savedDoc = view.state.doc;
  return {
    value: () => view.state.sliceDoc(),
    isDirty: () => !view.state.doc.eq(savedDoc),
    markSaved() { savedDoc = view.state.doc; },
    readOnly(value) {
      view.dispatch({ effects: lock.reconfigure([EditorState.readOnly.of(value)]) });
    },
    focus: () => view.focus(),
    search(replace) {
      if (!searchPanelOpen(view.state)) openSearchPanel(view);
      const panel = parent.querySelector(".find-panel");
      const toggle = panel.querySelector("[data-action=toggle]");
      const expanded = toggle.getAttribute("aria-expanded") === "true";
      if (expanded !== replace) toggle.click();
      const field = panel.querySelector(replace ? "[name=replace]" : "[main-field]");
      field.focus();
      field.select();
    },
    closeSearch: () => closeSearchPanel(view),
    fold: () => { foldAll(view); view.focus(); },
    unfold: () => { unfoldAll(view); view.focus(); },
  };
}
