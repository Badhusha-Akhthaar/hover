const { invoke } = window.__TAURI__.core;
const byId = (id) => document.getElementById(id);
const keyInput = byId("key");
const removeButton = byId("remove-key");
const useAi = byId("use-ai");
const modelSelect = byId("model");
const shortcutInput = byId("shortcut");

function status(id, text, isError = false) {
  const line = byId(id);
  line.textContent = text;
  line.classList.toggle("error", isError);
}

let keySaved = false;

function showAi() {
  byId("ai-settings").hidden = !useAi.checked;
  const text = keySaved ? "AI is on." : "AI needs an API key. Until you save one below, Hover uses only the dictionary.";
  status("ai-status", useAi.checked ? text : "");
}

function showKey(hasKey) {
  keySaved = hasKey;
  showAi();
  keyInput.placeholder = hasKey ? "Saved. Paste a new key to replace it" : "Paste your key";
  removeButton.hidden = !hasKey;
}

async function load() {
  const settings = await invoke("get_settings");
  useAi.checked = settings.useAi;
  showKey(settings.hasKey);
  if (settings.keyProblem) status("key-status", settings.keyProblem, true);
  modelSelect.replaceChildren(...settings.models.map(([id, name]) => new Option(name, id)));
  modelSelect.value = settings.model;
  shortcutInput.value = settings.shortcut;
  if (settings.shortcutProblem) status("shortcut-status", settings.shortcutProblem, true);
}

byId("key-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  try {
    await invoke("save_api_key", { key: keyInput.value });
    keyInput.value = "";
    showKey(true);
    status("key-status", "Key saved.");
  } catch (error) {
    status("key-status", String(error), true);
  }
});

removeButton.addEventListener("click", async () => {
  try {
    await invoke("remove_api_key");
    showKey(false);
    status("key-status", "Key removed.");
  } catch (error) {
    status("key-status", String(error), true);
  }
});

useAi.addEventListener("change", async () => {
  try {
    await invoke("set_use_ai", { useAi: useAi.checked });
    showAi();
  } catch (error) {
    useAi.checked = !useAi.checked;
    status("ai-status", String(error), true);
  }
});

modelSelect.addEventListener("change", async () => {
  try {
    await invoke("set_model", { model: modelSelect.value });
    status("model-status", "Saved.");
  } catch (error) {
    status("model-status", String(error), true);
  }
});

shortcutInput.addEventListener("keydown", async (event) => {
  // Tab still moves on, so the box is not a trap for keyboard users.
  if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
  event.preventDefault();
  if (event.repeat || ["Control", "Shift", "Alt", "Meta"].includes(event.key)) return;
  const keys = [
    event.ctrlKey && "Ctrl",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
    event.metaKey && "Super",
    event.code,
  ].filter(Boolean);
  try {
    shortcutInput.value = await invoke("set_shortcut", { shortcut: keys.join("+") });
    status("shortcut-status", "Saved.");
  } catch (error) {
    status("shortcut-status", String(error), true);
  }
});

load();
