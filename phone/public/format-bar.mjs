// Connects the formatting toolbar to the open note, and fits the note screen between the top of the
// display and the software keyboard so that only the note's text scrolls.
import { node } from './ui.mjs';

const element = id => document.getElementById(id);
const root = document.documentElement;
const viewport = window.visualViewport;
const workspace = element('workspace');
const page = element('page');
const tools = element('format-tools');
const bar = element('format-bar');
const toggle = element('format-toggle');
const options = element('format-options');
const dialog = element('link-dialog');
const address = element('link-address');
const open = element('link-open');
const menuButtons = [...bar.querySelectorAll('[data-menu]')];
const choices = {
  paragraph: [['p', 'Text'], ['h1', 'Heading 1'], ['h2', 'Heading 2'], ['h3', 'Heading 3']],
  fontSize: [['', 'Default size'], ...[8, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 72].map(size => [String(size), size + ' pt'])],
  spacing: [0, 2, 4, 6, 8, 10, 12, 16, 20, 24].map(size => [String(size), size + ' pt']),
  align: [['left', 'Left'], ['center', 'Center'], ['right', 'Right'], ['justify', 'Justify']],
  color: [['#eceefb', 'White'], ['#a2aac9', 'Gray'], ['#fb7f93', 'Red'], ['#f6c04f', 'Amber'], ['#5fdc92', 'Green'], ['#4fd6cf', 'Teal'], ['#6cabff', 'Blue'], ['#b08cff', 'Purple']],
  highlight: [['#80611a', 'Amber'], ['#742c42', 'Red'], ['#23614a', 'Green'], ['#1f5a66', 'Teal'], ['#28508a', 'Blue'], ['#553a96', 'Purple'], ['#444a68', 'Gray']],
};
const spacingKey = 'atlas:note-spacing';
let spacing = '8';
try {
  const saved = localStorage.getItem(spacingKey);
  if (choices.spacing.some(([value]) => value === saved)) spacing = saved;
} catch {
  // The usual spacing is used when browser storage is unavailable.
}
// Only changes how notes look on this device.
const showSpacing = () => element('formatted').style.setProperty('--note-gap', spacing + 'pt');
showSpacing();
let editor;
let linkRange;
let menu;

export function showFormatBar(target) {
  editor = target;
  tools.hidden = !target;
  expand(false);
}

// The text tools stay open until they are closed here or the keyboard goes away.
function expand(on) {
  bar.toggleAttribute('data-expanded', on);
  toggle.setAttribute('aria-expanded', String(on));
  toggle.setAttribute('aria-label', on ? 'Close text formatting' : 'Text formatting');
  for (const part of bar.querySelectorAll('[data-text-tools]')) part.hidden = !on;
  element('format-scroll').scrollLeft = 0;
  showMenu();
}

function showMenu(name) {
  menu = name;
  options.hidden = !name;
  options.replaceChildren();
  for (const button of menuButtons) button.setAttribute('aria-expanded', String(button.dataset.menu === name));
  if (!name) return;
  options.setAttribute('aria-label', bar.querySelector(`[data-menu="${name}"]`).getAttribute('aria-label'));
  if (name === 'text') {
    addChoices('paragraph');
    options.append(node('span', 'format-divider'));
    addChoices('fontSize');
  } else {
    addChoices(name);
  }
  options.scrollLeft = 0;
  followSelection();
}

function addChoices(action) {
  const swatches = action === 'color' || action === 'highlight';
  for (const [value, label] of choices[action]) {
    const button = node('button', '', swatches ? undefined : label);
    button.type = 'button';
    button.dataset.action = action;
    button.dataset.value = value;
    if (swatches) {
      const swatch = node('span', 'swatch');
      swatch.style.background = value;
      button.append(swatch);
      button.setAttribute('aria-label', label);
    }
    button.addEventListener('click', () => choose(action, value));
    options.append(button);
  }
  if (!swatches) return;
  const custom = node('label', '', 'Custom');
  const input = node('input');
  input.type = 'color';
  input.value = choices[action][0][0];
  input.addEventListener('change', () => choose(action, input.value));
  custom.append(input);
  options.append(custom);
}

function choose(action, value) {
  if (action === 'spacing') {
    spacing = value;
    showSpacing();
    try {
      localStorage.setItem(spacingKey, value);
    } catch {
      // It still applies until the app is closed.
    }
  } else {
    editor.apply(action, value);
  }
  followSelection();
}

function followSelection() {
  const state = editor?.state();
  if (!state) return;
  for (const button of bar.querySelectorAll('[data-format][aria-pressed]')) {
    button.setAttribute('aria-pressed', String(state.pressed(button.dataset.format)));
  }
  for (const button of options.querySelectorAll('button')) {
    const current = button.dataset.action === 'spacing' ? spacing : state[button.dataset.action];
    if (current !== undefined) button.setAttribute('aria-pressed', String(button.dataset.value === current));
  }
  keepCaretVisible();
}

function keepCaretVisible() {
  const selection = getSelection();
  if (!selection.rangeCount || !selection.isCollapsed || !page.contains(selection.anchorNode)) return;
  const range = selection.getRangeAt(0);
  const anchor = range.startContainer;
  const bounds = range.getClientRects()[0] ?? (anchor.nodeType === Node.ELEMENT_NODE ? anchor : anchor.parentElement).getBoundingClientRect();
  const area = page.getBoundingClientRect();
  // Use the toolbar's final place, since it may still be sliding in.
  const end = tools.offsetHeight ? workspace.getBoundingClientRect().top + tools.offsetTop : area.bottom;
  const below = bounds.top + 36 - end;
  const above = area.top + 8 - bounds.top;
  if (below > 0) page.scrollTop += below;
  else if (above > 0) page.scrollTop -= above;
}

// iOS lays the keyboard over the page and slides the page up behind it. Undo that slide and give the
// screen exactly the space that is left, so the header and toolbar never move with the text.
function fitKeyboard() {
  if (viewport.scale > 1.01) return;
  const covered = window.innerHeight - viewport.height;
  const keyboard = covered > 80;
  if (keyboard && !document.querySelector('dialog[open]')
    && (viewport.offsetTop || window.scrollY)) window.scrollTo(0, 0);
  const offset = Math.max(0, viewport.offsetTop);
  const wasOpen = root.hasAttribute('data-keyboard');
  const before = wasOpen ? tools.getBoundingClientRect().bottom : window.innerHeight;
  root.toggleAttribute('data-keyboard', keyboard);
  for (const [name, value] of [['--view-top', offset], ['--view-height', viewport.height], ['--keyboard', Math.max(0, covered - offset)]]) {
    if (keyboard) root.style.setProperty(name, value + 'px');
    else root.style.removeProperty(name);
  }
  const moved = before - tools.getBoundingClientRect().bottom;
  // The custom color picker and link form replace the keyboard for a moment. Keep the tools for them.
  if (wasOpen && !keyboard && !options.contains(document.activeElement) && !dialog.open) expand(false);
  // Rise with the keyboard instead of jumping into place.
  if (keyboard && !tools.hidden && Math.abs(moved) > 80 && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
    tools.animate([{ transform: `translateY(${moved}px)` }, { transform: 'none' }], { duration: 220, easing: 'cubic-bezier(.2, .8, .2, 1)' });
  }
}

// Keep the cursor in the note, so the keyboard stays open.
for (const type of ['pointerdown', 'mousedown']) {
  tools.addEventListener(type, event => { if (!event.target.closest('label')) event.preventDefault(); });
}
for (const button of bar.querySelectorAll('[data-format]')) {
  button.addEventListener('click', () => {
    editor.apply(button.dataset.format);
    followSelection();
  });
}
toggle.addEventListener('click', () => {
  const on = !bar.hasAttribute('data-expanded');
  expand(on);
  // Bring up the keyboard if the cursor is not in the note yet.
  if (on && document.activeElement !== element('formatted')) editor.select(editor.range());
  if (on) element('format-scroll').animate([{ opacity: 0, transform: 'translateX(-12px)' }, { opacity: 1, transform: 'none' }], { duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 160, easing: 'ease-out' });
});
for (const button of menuButtons) {
  button.addEventListener('click', () => showMenu(menu === button.dataset.menu ? undefined : button.dataset.menu));
}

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
if (viewport) {
  viewport.addEventListener('resize', () => {
    fitKeyboard();
    keepCaretVisible();
  });
  viewport.addEventListener('scroll', fitKeyboard);
}
