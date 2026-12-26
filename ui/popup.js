const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const content = document.getElementById("content");

// Everything goes in as text, never as HTML: the words come from other apps, the
// dictionary and AI.
function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function heading(term, detail) {
  const line = element("h1", "", term);
  if (detail) line.append(" ", element("small", "", detail));
  return line;
}

function button(text, action, className) {
  const node = element("button", className, text);
  node.addEventListener("click", action);
  return node;
}

// Until More is pressed: this many meanings of the first part of speech, one of each other part,
// and this many parts.
const FIRST_MEANINGS = 3;
const FIRST_PARTS = 4;

function partNodes(part, count) {
  const nodes = [element("h2", "", part.partOfSpeech)];
  const list = element("ul");
  for (const { definition, example } of part.meanings.slice(0, count)) {
    const item = element("li", "", definition);
    if (example) item.append(element("p", "example", example));
    list.append(item);
  }
  nodes.push(list);
  if (part.synonyms.length) {
    nodes.push(element("p", "note", `Similar: ${part.synonyms.join(", ")}`));
  }
  return nodes;
}

function dictionaryNodes({ entry, askAi }, expanded) {
  const parts = expanded ? entry.parts : entry.parts.slice(0, FIRST_PARTS);
  const count = (index) => (expanded ? Infinity : index === 0 ? FIRST_MEANINGS : 1);
  const hidden =
    parts.length < entry.parts.length ||
    parts.some((part, index) => part.meanings.length > count(index));
  const actions = element("div", "actions");
  if (hidden) actions.append(button("More", () => render(true)));
  if (askAi) actions.append(button("Ask AI", () => invoke("ask_ai")));
  const credit = element("p", "note", "From ");
  credit.append(
    button("Wiktionary", () => invoke("open_source"), "link"),
    ` (${entry.licence}), shortened, via FreeDictionaryAPI.com`,
  );
  return [
    heading(entry.word, entry.pronunciation),
    ...parts.flatMap((part, index) => partNodes(part, count(index))),
    ...(actions.children.length ? [actions] : []),
    credit,
  ];
}

function aiNodes({ term, definition, model }) {
  const { partOfSpeech, meaning, example } = definition;
  const nodes = [heading(term, partOfSpeech), element("p", "", meaning)];
  if (example) nodes.push(element("p", "example", example));
  nodes.push(element("p", "note", `AI answer from ${model}`));
  return nodes;
}

function nodesFor(view, expanded) {
  if (view.kind === "loading") {
    return [heading(view.term), element("p", "loading", view.text)];
  }
  if (view.kind === "dictionary") return dictionaryNodes(view, expanded);
  if (view.kind === "ai") return aiNodes(view);
  const nodes = [element("p", "", view.text)];
  if (view.askAi) nodes.push(button("Ask AI", () => invoke("ask_ai")));
  if (view.settingsButton) nodes.push(button("Open Settings", () => invoke("open_settings")));
  return nodes;
}

async function render(expanded = false) {
  const shown = await invoke("popup_view");
  const nodes = shown ? nodesFor(shown.view, expanded) : [];
  if (shown?.clipboardLost) {
    nodes.push(element("p", "note", "Hover couldn't put your clipboard back as it was."));
  }
  content.replaceChildren(...nodes);
  if (!expanded) scrollTo(0, 0);
  if (shown) await invoke("popup_resize", { height: Math.ceil(content.offsetHeight) });
}

addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("popup_close");
});
listen("popup-changed", () => render()).then(() => render());
