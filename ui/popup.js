const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const content = document.getElementById("content");

// Everything goes in as text, never as HTML: the words come from other apps and from the model.
function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function heading(term, partOfSpeech) {
  const line = element("h1", "", term);
  if (partOfSpeech) line.append(" ", element("small", "", partOfSpeech));
  return line;
}

function nodesFor(view) {
  if (view.kind === "loading") {
    return [heading(view.term), element("p", "loading", "Looking it up…")];
  }
  if (view.kind === "meaning") {
    const { partOfSpeech, meaning, example } = view.definition;
    const nodes = [heading(view.term, partOfSpeech), element("p", "", meaning)];
    if (example) nodes.push(element("p", "example", example));
    if (view.clipboardLost) {
      nodes.push(element("p", "note", "Hover couldn't put your clipboard back as it was."));
    }
    return nodes;
  }
  const nodes = [element("p", "", view.text)];
  if (view.settingsButton) {
    const button = element("button", "", "Open Settings");
    button.addEventListener("click", () => invoke("open_settings"));
    nodes.push(button);
  }
  return nodes;
}

async function render() {
  const view = await invoke("popup_view");
  content.replaceChildren(...(view ? nodesFor(view) : []));
  if (view) await invoke("popup_resize", { height: Math.ceil(content.offsetHeight) });
}

addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("popup_close");
});
listen("popup-changed", render).then(render);
