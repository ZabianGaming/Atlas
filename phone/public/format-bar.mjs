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
const options = element('format-options');
const dialog = element('link-dialog');
const address = element('link-address');
const open = element('link-open');
const menuButtons = [...bar.querySelectorAll('[data-menu]')];
const menus = {
  paragraph: [['p', 'Text'], ['h1', 'Heading 1'], ['h2', 'Heading 2'], ['h3', 'Heading 3']],
  fontSize: [['', 'Default'], ...[8, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 72].map(size => [String(size), size + ' pt'])],
  align: [['left', 'Left'], ['center', 'Center'], ['right', 'Right'], ['justify', 'Justify']],
  color: [['#eceefb', 'White'], ['#a2aac9', 'Gray'], ['#fb7f93', 'Red'], ['#f6c04f', 'Amber'], ['#5fdc92', 'Green'], ['#4fd6cf', 'Teal'], ['#6cabff', 'Blue'], ['#b08cff', 'Purple']],
  highlight: [['#80611a', 'Amber'], ['#742c42', 'Red'], ['#23614a', 'Green'], ['#1f5a66', 'Teal'], ['#28508a', 'Blue'], ['#553a96', 'Purple'], ['#444a68', 'Gray']],
};
let editor;
let linkRange;
let menu;

export function showFormatBar(target) {
  editor = target;
  tools.hidden = !target;
  bar.scrollLeft = 0;
  showMenu();
}

function showMenu(name) {
  menu = name;
  options.hidden = !name;
  options.replaceChildren();
  for (const button of menuButtons) button.setAttribute('aria-expanded', String(button.dataset.menu === name));
  if (!name) return;
  options.setAttribute('aria-label', bar.querySelector(`[data-menu="${name}"]`).getAttribute('aria-label'));
  const swatches = name === 'color' || name === 'highlight';
  for (const [value, label] of menus[name]) {
    const button = node('button', '', swatches ? undefined : label);
    button.type = 'button';
    button.dataset.value = value;
    if (swatches) {
      const swatch = node('span', 'swatch');
      swatch.style.background = value;
      button.append(swatch);
      button.setAttribute('aria-label', label);
    }
    button.addEventListener('click', () => choose(name, value));
    options.append(button);
  }
  if (swatches) {
    const custom = node('label', '', 'Custom');
    const input = node('input');
    input.type = 'color';
    input.value = menus[name][0][0];
    input.addEventListener('change', () => choose(name, input.value));
    custom.append(input);
    options.append(custom);
  }
  options.scrollLeft = 0;
  followSelection();
}

function choose(name, value) {
  editor.apply(name, value);
  showMenu();
  followSelection();
}

function followSelection() {
  const state = editor?.state();
  if (!state) return;
  for (const button of bar.querySelectorAll('[data-format][aria-pressed]')) {
    button.setAttribute('aria-pressed', String(state.pressed(button.dataset.format)));
  }
  element('paragraph-style').textContent = menus.paragraph.find(([value]) => value === state.paragraph)[1];
  element('font-size').textContent = state.fontSize ? state.fontSize + ' pt' : 'Size';
  if (state[menu] !== undefined) {
    for (const button of options.children) button.setAttribute('aria-pressed', String(button.dataset.value === state[menu]));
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
  const below = bounds.top + 36 - area.bottom;
  const above = area.top + 8 - bounds.top;
  if (below > 0) page.scrollTop += below;
  else if (above > 0) page.scrollTop -= above;
}

// iOS lays the keyboard over the page and slides the page up behind it. Undo that slide and give the
// note screen exactly the space that is left, so the header and toolbar never move with the text.
function fitKeyboard() {
  if (viewport.scale > 1.01) return;
  const covered = window.innerHeight - viewport.height;
  const keyboard = covered > 80;
  if (keyboard && workspace.hasAttribute('data-editing') && !document.querySelector('dialog[open]')
    && (viewport.offsetTop || window.scrollY)) window.scrollTo(0, 0);
  const offset = Math.max(0, viewport.offsetTop);
  const before = tools.getBoundingClientRect().bottom;
  root.toggleAttribute('data-keyboard', keyboard);
  for (const [name, value] of [['--view-top', offset], ['--view-height', viewport.height], ['--keyboard', Math.max(0, covered - offset)]]) {
    if (keyboard) root.style.setProperty(name, value + 'px');
    else root.style.removeProperty(name);
  }
  const moved = before - tools.getBoundingClientRect().bottom;
  // Ride up and down with the keyboard instead of jumping to the new place.
  if (!tools.hidden && Math.abs(moved) > 80 && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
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
