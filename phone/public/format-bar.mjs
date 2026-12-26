// Connects the formatting toolbar to the open note and keeps it above the software keyboard.
const element = id => document.getElementById(id);
const bar = element('format-bar');
const dialog = element('link-dialog');
const address = element('link-address');
const open = element('link-open');
const choices = [...bar.querySelectorAll('[data-choice]')];
let editor;
let linkRange;

export function showFormatBar(target) {
  editor = target;
  bar.hidden = !target;
  bar.scrollLeft = 0;
}

function followSelection() {
  const state = editor?.state();
  if (!state) return;
  for (const button of bar.querySelectorAll('[aria-pressed]')) {
    button.setAttribute('aria-pressed', String(state.pressed(button.dataset.format)));
  }
  for (const choice of choices) {
    if (choice.nodeName !== 'SELECT') continue;
    choice.value = state[choice.dataset.choice];
    if (choice.selectedIndex < 0) choice.value = '';
  }
  keepCaretVisible();
}

function keepCaretVisible() {
  const selection = getSelection();
  if (!selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const anchor = range.startContainer;
  const bounds = range.getClientRects()[0] ?? (anchor.nodeType === Node.ELEMENT_NODE ? anchor : anchor.parentElement).getBoundingClientRect();
  const hidden = bounds.top + 28 - (bar.getBoundingClientRect().top - 8);
  if (hidden > 0) window.scrollBy(0, hidden);
}

function followKeyboard() {
  const { height, offsetTop } = window.visualViewport;
  const covered = Math.max(0, Math.round(window.innerHeight - height - offsetTop));
  document.documentElement.style.setProperty('--keyboard', covered + 'px');
}

for (const button of bar.querySelectorAll('button')) {
  // Keep the cursor in the note, so the keyboard stays open.
  for (const type of ['pointerdown', 'mousedown']) button.addEventListener(type, event => event.preventDefault());
}
for (const button of bar.querySelectorAll('[data-format]')) {
  button.addEventListener('click', () => {
    editor.apply(button.dataset.format);
    followSelection();
  });
}
for (const choice of choices) choice.addEventListener('change', () => editor.apply(choice.dataset.choice, choice.value));

function showAddress() {
  address.setCustomValidity('');
  open.hidden = !/^(?:https?:\/\/|mailto:)/i.test(address.value);
  if (!open.hidden) open.href = address.value;
}

element('format-link').addEventListener('click', () => {
  linkRange = editor.range();
  address.value = editor.state()?.link ?? '';
  element('link-remove').hidden = !address.value;
  showAddress();
  dialog.showModal();
});
address.addEventListener('input', showAddress);
element('link-cancel').addEventListener('click', () => dialog.close());
element('link-remove').addEventListener('click', () => {
  dialog.close();
  editor.link(linkRange, '');
});
element('link-form').addEventListener('submit', event => {
  event.preventDefault();
  let url = address.value.trim();
  if (/^[\w-]+(?:\.[\w-]+)+(?:[/?#]|$)/.test(url)) url = 'https://' + url;
  if (!/^(?:https?:\/\/|mailto:)\S+$/i.test(url)) {
    address.setCustomValidity('Enter a web address or mailto link.');
    address.reportValidity();
    return;
  }
  dialog.close();
  editor.link(linkRange, url);
});
document.addEventListener('selectionchange', followSelection);
if (window.visualViewport) {
  window.visualViewport.addEventListener('resize', followKeyboard);
  window.visualViewport.addEventListener('scroll', followKeyboard);
}
