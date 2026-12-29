// Edits a note's Markdown as formatted text. It writes the same Markdown as the desktop editor in
// assets/note-editor.js, and leaves the source of untouched blocks exactly as it was.
import { Marked } from './vendor/marked.esm.js';
import { showPhotos, splitPhotos } from './note-photos.mjs';
import { node } from './ui.mjs';

const marked = new Marked({ gfm: true, breaks: true });
const { TurndownService, turndownPluginGfm } = globalThis;
const aligned = 'P,H1,H2,H3,H4,H5,H6';
const textTab = ' ';
const keep = new Set(('P,H1,H2,H3,H4,H5,H6,UL,OL,LI,BLOCKQUOTE,PRE,CODE,EM,STRONG,DEL,U,SUB,SUP,BR,HR,'
  + 'TABLE,THEAD,TBODY,TR,TH,TD').split(','));

function hex(value) {
  if (/^#[\da-f]{6}$/i.test(value ?? '')) return value.toLowerCase();
  const rgb = value?.match(/^rgb\(\s*(\d+),\s*(\d+),\s*(\d+)\s*\)$/);
  return rgb ? '#' + rgb.slice(1).map(channel => Number(channel).toString(16).padStart(2, '0')).join('') : null;
}

// The styles Atlas writes. Anything else in a style attribute is shown as text.
const styleValues = {
  'font-size': value => /^\d+pt$/.test(value) && parseInt(value, 10) >= 8 && parseInt(value, 10) <= 72,
  color: value => /^#[\da-f]{6}$/i.test(value),
  'background-color': value => /^#[\da-f]{6}$/i.test(value),
  'text-align': value => ['left', 'center', 'right', 'justify'].includes(value),
  display: value => value === 'block',
  'margin-left': value => /^\d+px$/.test(value) && parseInt(value, 10) <= 240,
};

function parseStyle(style) {
  const values = [];
  for (const declaration of style.split(';').filter(part => part.trim())) {
    const [property, value] = declaration.split(':').map(part => part.trim());
    if (!styleValues[property]?.(value ?? '')) return null;
    values.push([property, value]);
  }
  return values.length ? values : null;
}

const allowedHtml = tag => /^<\/?(?:u|sub|sup|span)>$/.test(tag)
  || Boolean(parseStyle(tag.match(/^<span style="([^"]*)">$/)?.[1] ?? ''));

function safeUrl(value) {
  try {
    return ['http:', 'https:', 'mailto:'].includes(new URL(value, location.href).protocol);
  } catch {
    return false;
  }
}

// Content the phone cannot edit is shown in place and saved back unchanged.
function rawPart(tag, source, text) {
  const part = node(tag, 'note-raw', text);
  part.contentEditable = 'false';
  part.dataset.raw = source;
  return part;
}

function inlineMarkup(tokens) {
  // Escape raw HTML before rendering, except the inline formatting that Atlas writes.
  marked.walkTokens(tokens, token => {
    if (token.type === 'html' && !allowedHtml(token.raw)) Object.assign(token, { type: 'text', text: token.raw, escaped: false, tokens: undefined });
    if (token.type === 'image') Object.assign(token, { type: 'codespan', text: '' + token.raw });
  });
  return marked.parser(tokens);
}

function clean(source, target, photos) {
  for (const child of source.childNodes) {
    if (child.nodeType === Node.TEXT_NODE) {
      if (!child.data.trim() && child.data.includes('\n') && !target.closest('pre')) continue;
      for (const [index, text] of child.data.split(/(\d+)/).entries()) {
        if (index % 2) {
          const image = node('img', 'note-photo');
          const photo = photos[Number(text)];
          image.alt = photo.alt;
          image.dataset.raw = photo.source;
          if (photo.file) {
            image.dataset.file = photo.file;
            image.classList.add('note-file');
          } else image.dataset.photo = photo.id;
          const width = photo.source.match(/--note-photo-width:(\d+px)/)?.[1];
          if (width) image.style.width = width;
          target.append(image);
        } else if (text) target.append(target.lastChild?.nodeName === 'INPUT' ? text.trimStart() : text);
      }
      continue;
    }
    const { nodeName } = child;
    if (nodeName === 'CODE' && child.textContent.startsWith('')) {
      const markdown = child.textContent.slice(1);
      target.append(rawPart('span', markdown, markdown));
      continue;
    }
    if (nodeName === 'INPUT') {
      const item = target.closest('li');
      const box = node('input');
      box.type = 'checkbox';
      box.toggleAttribute('checked', child.hasAttribute('checked'));
      if (item) item.prepend(box);
      continue;
    }
    let element;
    if (keep.has(nodeName)) {
      element = document.createElement(nodeName);
      const align = child.getAttribute('align');
      if (['left', 'center', 'right'].includes(align)) element.setAttribute('align', align);
      if (nodeName === 'OL' && child.hasAttribute('start')) element.setAttribute('start', child.getAttribute('start'));
      if (nodeName === 'CODE' && child.className) element.className = child.className;
    } else if (nodeName === 'A' && safeUrl(child.getAttribute('href'))) {
      element = document.createElement('a');
      element.setAttribute('href', child.getAttribute('href'));
      if (child.title) element.title = child.title;
    } else if (nodeName === 'SPAN') {
      element = document.createElement('span');
      for (const [property, value] of parseStyle(child.getAttribute('style') ?? '') ?? []) element.style.setProperty(property, value);
    } else {
      clean(child, target, photos);
      continue;
    }
    target.append(element);
    clean(child, element, photos);
  }
}

// Alignment and indentation belong on the paragraph so the toolbar can change them.
function liftLayout(block) {
  const span = block.firstElementChild;
  if (!block.matches(aligned) || span?.nodeName !== 'SPAN' || span.style.display !== 'block'
    || block.textContent.trim() !== span.textContent.trim()) return;
  block.style.textAlign = span.style.textAlign;
  block.style.marginLeft = span.style.marginLeft;
  for (const property of ['display', 'text-align', 'margin-left']) span.style.removeProperty(property);
  if (!span.style.length) span.replaceWith(...span.childNodes);
}

function signature(element) {
  const copy = element.cloneNode(true);
  for (const image of [copy, ...copy.querySelectorAll('img')]) image.removeAttribute('src');
  return copy.outerHTML;
}

function createConverter(colors) {
  const converter = new TurndownService({
    headingStyle: 'atx', codeBlockStyle: 'fenced', bulletListMarker: '-',
    blankReplacement: (_content, element) => {
      const tabs = '&emsp;'.repeat(element.textContent.split(textTab).length - 1);
      return element.isBlock ? '\n\n' + tabs + '\n\n' : tabs;
    },
  });
  const escape = converter.escape.bind(converter);
  converter.escape = text => escape(text.replaceAll(' ', ' ')).replaceAll(textTab, '&emsp;');
  converter.use(turndownPluginGfm.gfm);
  const layout = element => {
    const align = element.style.textAlign || element.getAttribute('align');
    const margin = element.style.marginLeft;
    return [
      styleValues['text-align'](align) ? 'text-align:' + align : '',
      styleValues['margin-left'](margin) ? 'margin-left:' + margin : '',
    ].filter(Boolean);
  };
  const inline = element => {
    // Browsers add their own colors when lines are joined. Save only the ones chosen for this note.
    const color = hex(element.style.color || element.getAttribute('color'));
    const highlight = hex(element.style.backgroundColor);
    return [
      styleValues['font-size'](element.style.fontSize) ? 'font-size:' + element.style.fontSize : '',
      colors.has(color) ? 'color:' + color : '', colors.has(highlight) ? 'background-color:' + highlight : '',
    ].filter(Boolean);
  };
  const styled = (content, styles) => styles.length ? `<span style="${styles.join(';')}">${content}</span>` : content;
  converter.addRule('paragraphDiv', { filter: 'div', replacement: content => '\n\n' + content + '\n\n' });
  converter.addRule('inlineFormatting', {
    filter: ['span', 'font', 'u', 'sub', 'sup', 'b', 'strong', 'i', 'em', 's', 'strike', 'del'],
    replacement: (content, element) => {
      if (!content.trim()) return content;
      const tag = element.nodeName.toLowerCase();
      const block = layout(element);
      let result = styled(content, inline(element).concat(block.length ? ['display:block', ...block] : []));
      if (['u', 'sub', 'sup'].includes(tag)) result = `<${tag}>${result}</${tag}>`;
      if (['b', 'strong'].includes(tag)) result = '**' + result + '**';
      if (['i', 'em'].includes(tag)) result = '*' + result + '*';
      if (['s', 'strike', 'del'].includes(tag)) result = '~~' + result + '~~';
      return result;
    },
  });
  converter.addRule('paragraphLayout', {
    filter: element => element.matches(aligned + ',div') && layout(element).length > 0,
    replacement: (content, element) => {
      if (!content.trim()) return '';
      const heading = /^H\d$/.test(element.nodeName) ? '#'.repeat(Number(element.nodeName[1])) + ' ' : '';
      return '\n\n' + heading + styled(content.trim(), ['display:block', ...layout(element)]) + '\n\n';
    },
  });
  converter.addRule('unchanged', {
    filter: element => element.dataset?.raw !== undefined,
    replacement: (_content, element) => element.nodeName === 'DIV' ? '\n\n' + element.dataset.raw + '\n\n' : element.dataset.raw,
  });
  return converter;
}

const inlineCommands = ['bold', 'italic', 'underline', 'strikeThrough', 'subscript', 'superscript'];
const appendBlock = (text, next) => text ? text.replace(/\n*$/, '\n\n') + next : next;

// Marked drops spaces at the end of some lines. Find the block's exact source at or just after `position`.
function locate(text, raw, position) {
  const start = position + text.slice(position).search(/\S|$/);
  for (const from of [position, start]) if (text.startsWith(raw, from)) return [from, raw];
  const lines = raw.trim().split('\n').map(line => line.trimEnd().replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const pattern = new RegExp(lines.join('[ \\t]*\\n'), 'y');
  pattern.lastIndex = start;
  const match = pattern.exec(text);
  return match && [start, match[0]];
}

/** Opens `source` in `editor`. Returns nothing if the note can only be edited as plain text. */
export function openFormatted(editor, source, onInput) {
  if (/[-\r]/.test(source)) return;
  const photos = [];
  const marker = index => `${index}`;
  const text = splitPhotos(source).map(part => part.id ? marker(photos.push(part) - 1) : part.text).join('');
  const restore = markdown => markdown.replace(/(\d+)/g, (_match, index) => photos[index].source);
  const tokens = marked.lexer(text);
  const blocks = new Map();
  const fragment = document.createDocumentFragment();
  let position = 0;
  let end = 0;
  for (const token of tokens) {
    const found = locate(text, token.raw, position);
    if (!found) return;
    const [start, raw] = found;
    position = start + raw.length;
    if (token.type === 'space' || token.type === 'def') continue;
    let element;
    if (token.type === 'html') {
      element = rawPart('div', restore(raw).trimEnd(), raw.trim());
    } else {
      const single = [token];
      single.links = tokens.links;
      const parsed = new DOMParser().parseFromString(inlineMarkup(single), 'text/html').body;
      const holder = node('div');
      clean(parsed, holder, photos);
      if (holder.childNodes.length !== 1 || !holder.firstElementChild) return;
      element = holder.firstElementChild;
      liftLayout(element);
    }
    fragment.append(element);
    blocks.set(element, {
      index: blocks.size, prefix: restore(text.slice(end, start)), markdown: restore(raw), html: signature(element),
    });
    end = position;
  }
  if (text.slice(position).trim()) return;
  const tail = restore(text.slice(end));
  const colors = new Set((source.match(/#[\da-f]{6}\b/gi) ?? []).map(color => color.toLowerCase()));
  const converter = createConverter(colors);
  const lifetime = new AbortController();
  const listen = (target, type, listener) => target.addEventListener(type, listener, { signal: lifetime.signal });
  let lastRange;
  let typingStyles;

  if (!blocks.size) {
    const paragraph = node('p');
    paragraph.append(node('br'));
    fragment.append(paragraph);
  }
  editor.replaceChildren(fragment);
  editor.contentEditable = 'true';
  const loadedPhotos = showPhotos([...editor.querySelectorAll('img[data-photo], img[data-file]')]);

  function convert(elements) {
    const holder = node('div');
    holder.append(...elements.map(element => element.cloneNode(true)));
    // Browsers end some lines with an invisible break to hold the cursor.
    for (const line of holder.querySelectorAll('br')) {
      if (line.previousSibling && !line.closest('pre') && (!line.nextSibling || line.nextElementSibling?.matches('ul,ol'))) line.remove();
    }
    return converter.turndown(holder);
  }

  function markdown() {
    const parts = [];
    let pending = [];
    const flush = () => {
      const converted = pending.length ? convert(pending) : '';
      if (converted) parts.push({ text: converted });
      pending = [];
    };
    for (const child of editor.childNodes) {
      const block = blocks.get(child);
      if (!block) {
        pending.push(child);
        continue;
      }
      flush();
      const converted = signature(child) === block.html ? block.markdown : convert([child]);
      if (converted) parts.push({ block, text: converted === block.markdown ? converted : converted + block.markdown.match(/\n*$/)[0] });
    }
    flush();
    let result = '';
    let previous = -1;
    const joined = new Set();
    for (const { block, text: part } of parts) {
      if (block && block.index === previous + 1) {
        result += block.prefix + part;
        joined.add(block);
      } else {
        result = appendBlock(result, part);
      }
      previous = block ? block.index : NaN;
    }
    // Keep link definitions and other text that has no visible block of its own.
    for (const block of blocks.values()) {
      if (!joined.has(block) && block.prefix.trim()) result = appendBlock(result, block.prefix.trim());
    }
    if (previous === blocks.size - 1) return result + tail;
    if (tail.trim()) result = appendBlock(result, tail.trim());
    return result && !result.endsWith('\n') ? result + '\n' : result;
  }

  function showEmpty() {
    editor.toggleAttribute('data-empty', !editor.textContent.trim() && !editor.querySelector('img,input,li,hr,table'));
  }

  function changed() {
    // The page's security policy ignores styles written by editing commands until a script sets them.
    for (const styled of editor.querySelectorAll('[style]')) {
      if (!styled.style.length) styled.style.cssText = styled.getAttribute('style');
    }
    showEmpty();
    onInput(markdown());
  }

  function range() {
    const selection = getSelection();
    if (selection.rangeCount && editor.contains(selection.anchorNode) && editor.contains(selection.focusNode)) {
      return selection.getRangeAt(0).cloneRange();
    }
    if (lastRange && editor.contains(lastRange.commonAncestorContainer)) return lastRange.cloneRange();
    const all = document.createRange();
    all.selectNodeContents(editor.lastElementChild ?? editor);
    all.collapse(false);
    return all;
  }

  function select(target) {
    editor.focus({ preventScroll: true });
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(target);
  }

  const parentElement = target => target?.nodeType === Node.ELEMENT_NODE ? target : target?.parentElement;
  const currentElement = () => parentElement(getSelection().anchorNode);
  const currentItem = () => currentElement()?.closest('li');
  const checkbox = item => item?.querySelector(':scope > input[type="checkbox"]');

  function selected(selector) {
    const target = range();
    const found = [...editor.querySelectorAll(selector)].filter(element => target.intersectsNode(element));
    // A list item contains its nested items. Act on the innermost ones.
    return found.filter(element => !found.some(other => other !== element && element.contains(other)
      && !element.contains(target.startContainer.nodeType === Node.TEXT_NODE ? null : target.startContainer)));
  }

  function addCheckbox(item) {
    if (checkbox(item)) return;
    const box = node('input');
    box.type = 'checkbox';
    item.prepend(box);
    if (!item.textContent.trim()) {
      // Put the cursor after the box in an empty item.
      const after = document.createRange();
      after.setStartAfter(box);
      select(after);
    }
  }

  function setList(type) {
    let items = selected('li');
    if (items.length) {
      if (items.every(item => item.parentElement.nodeName === type && !checkbox(item))) {
        for (const item of items) while (editor.contains(item)) outdentItem(item);
        return;
      }
      for (const item of items) checkbox(item)?.remove();
      for (const list of new Set(items.map(item => item.parentElement))) {
        if (list.nodeName !== type) moveItem(() => {
          const changedList = node(type.toLowerCase());
          changedList.append(...list.childNodes);
          list.replaceWith(changedList);
        });
      }
      return;
    }
    const target = range();
    // Text can sit directly in the editor after everything has been deleted.
    if ([...editor.childNodes].some(child => child.nodeType === Node.TEXT_NODE) || !editor.childNodes.length) {
      document.execCommand('formatBlock', false, 'p');
    }
    const lines = [...editor.children].filter(block => block.matches(aligned + ',div:not(.note-raw)') && range().intersectsNode(block));
    if (!lines.length) return;
    select(target);
    moveItem(() => {
      const list = node(type.toLowerCase());
      lines[0].before(list);
      for (const line of lines) {
        const item = node('li');
        item.append(...line.childNodes);
        if (!item.hasChildNodes()) item.append(node('br'));
        line.remove();
        list.append(item);
      }
      return list.firstElementChild;
    });
  }

  function toggleChecklist() {
    let items = selected('li');
    if (items.length && items.every(checkbox)) {
      for (const item of items) checkbox(item).remove();
      return;
    }
    if (!items.length) {
      setList('UL');
      items = selected('li');
    }
    items.forEach(addCheckbox);
  }

  // Browsers disagree on how to move list items, so change the list directly and keep the cursor.
  function moveItem(change) {
    const { anchorNode, anchorOffset, focusNode, focusOffset } = getSelection();
    const replacement = change();
    if (replacement) {
      const start = document.createRange();
      start.selectNodeContents(replacement);
      start.collapse(true);
      if (!editor.contains(anchorNode) || anchorNode.nodeType !== Node.TEXT_NODE) {
        select(start);
        return;
      }
    }
    getSelection().setBaseAndExtent(anchorNode, anchorOffset, focusNode, focusOffset);
  }

  function indentItem(item) {
    const previous = item.previousElementSibling;
    if (!previous) return;
    moveItem(() => {
      const last = previous.lastElementChild;
      const list = last?.matches('ul,ol') ? last : previous.appendChild(node(item.parentElement.nodeName.toLowerCase()));
      list.append(item);
    });
  }

  function outdentItem(item) {
    const list = item.parentElement;
    const parent = list.parentElement.closest('li');
    const following = [];
    for (let next = item.nextElementSibling; next; next = next.nextElementSibling) following.push(next);
    moveItem(() => {
      if (parent && editor.contains(parent)) {
        if (following.length) {
          const last = item.lastElementChild;
          (last?.matches('ul,ol') ? last : item.appendChild(node(list.nodeName.toLowerCase()))).append(...following);
        }
        parent.after(item);
        if (!list.children.length) list.remove();
        return;
      }
      // At the top level the item leaves the list and becomes a paragraph.
      const paragraph = node('p');
      const rest = [];
      checkbox(item)?.remove();
      for (const child of [...item.childNodes]) {
        if (child.nodeType === Node.ELEMENT_NODE && child.matches('ul,ol')) rest.push(child);
        else if (child.nodeName === 'P') paragraph.append(...child.childNodes);
        else paragraph.append(child);
      }
      if (!paragraph.hasChildNodes()) paragraph.append(node('br'));
      list.after(paragraph, ...rest);
      if (following.length) {
        const remainder = list.cloneNode(false);
        remainder.append(...following);
        (rest.at(-1) ?? paragraph).after(remainder);
      }
      item.remove();
      if (!list.children.length) list.remove();
      return paragraph;
    });
  }

  function indent(direction) {
    const items = selected('li');
    if (items.length) {
      for (const item of items) (direction > 0 ? indentItem : outdentItem)(item);
      return;
    }
    for (const block of selected(aligned)) {
      const margin = Math.max(0, Math.min(240, (parseInt(block.style.marginLeft, 10) || 0) + 24 * direction));
      block.style.marginLeft = margin ? margin + 'px' : '';
    }
  }

  function setFontSize(size) {
    document.execCommand('fontSize', false, '7');
    for (const font of editor.querySelectorAll('font[size="7"]')) {
      font.removeAttribute('size');
      if (size) font.style.fontSize = size + 'pt';
      for (const inner of font.querySelectorAll('font,span')) inner.style.fontSize = '';
    }
  }

  const run = command => () => document.execCommand(command);
  const actions = {
    bold: run('bold'), italic: run('italic'), underline: run('underline'), strikeThrough: run('strikeThrough'),
    subscript: run('subscript'), superscript: run('superscript'), clear: run('removeFormat'),
    bullets: () => setList('UL'), numbers: () => setList('OL'),
    checklist: toggleChecklist, indent: () => indent(1), outdent: () => indent(-1),
    paragraph: value => document.execCommand('formatBlock', false, value),
    fontSize: setFontSize,
    align: value => {
      for (const block of selected(aligned)) {
        block.removeAttribute('align');
        block.style.textAlign = value === 'left' ? '' : value;
      }
    },
    color: value => { colors.add(value); document.execCommand('foreColor', false, value); },
    highlight: value => { colors.add(value); document.execCommand('hiliteColor', false, value); },
  };

  listen(editor, 'input', event => {
    if (event.inputType === 'insertParagraph') {
      // A style turned off just before Return would otherwise come back on the new line.
      inlineCommands.forEach((command, index) => {
        if (typingStyles && !typingStyles[index] && document.queryCommandState(command)) document.execCommand(command);
      });
      typingStyles = undefined;
      const item = currentItem();
      if (checkbox(item?.previousElementSibling)) {
        addCheckbox(item);
        checkbox(item).removeAttribute('checked');
        checkbox(item).checked = false;
      }
    }
    changed();
  });
  listen(editor, 'change', event => {
    if (!event.target.matches('input[type="checkbox"]')) return;
    event.target.toggleAttribute('checked', event.target.checked);
    changed();
  });
  listen(editor, 'paste', event => {
    event.preventDefault();
    const lines = (event.clipboardData?.getData('text/plain') ?? '').replace(/\r\n?/g, '\n').split('\n');
    const holder = node('div');
    if (lines.length === 1 || currentElement()?.closest('pre')) {
      document.execCommand('insertText', false, lines.join('\n'));
      return;
    }
    for (const line of lines.filter(value => value.trim())) holder.append(node('p', '', line));
    document.execCommand('insertHTML', false, holder.innerHTML);
  });
  listen(editor, 'beforeinput', event => {
    if (event.isComposing || !event.cancelable) return;
    const selection = getSelection();
    const element = currentElement();
    const item = currentItem();
    if (item && selection.isCollapsed && ['insertParagraph', 'deleteContentBackward'].includes(event.inputType)) {
      // Return on an empty item, or Delete at the start of one, moves it out a level.
      const before = document.createRange();
      before.selectNodeContents(item);
      if (event.inputType === 'deleteContentBackward') before.setEnd(selection.anchorNode, selection.anchorOffset);
      if (!before.toString().trim() && !before.cloneContents().querySelector('img,ul,ol,.note-raw')) {
        event.preventDefault();
        outdentItem(item);
        changed();
        return;
      }
    }
    if (event.inputType === 'insertParagraph') typingStyles = inlineCommands.map(command => document.queryCommandState(command));
    if (event.inputType !== 'insertText' || event.data !== ' ' || item || !selection.isCollapsed
      || !element || element.closest('pre,h1,h2,h3,h4,h5,h6,table')) return;
    // Turn "- ", "* ", "1. " and "[] " at the start of a line into a list.
    const block = element.closest('p,div');
    const before = document.createRange();
    before.selectNodeContents(block);
    before.setEnd(selection.anchorNode, selection.anchorOffset);
    const command = { '-': 'bullets', '*': 'bullets', '1.': 'numbers', '[]': 'checklist' }[before.toString()];
    if (!command) return;
    event.preventDefault();
    select(before);
    document.execCommand('delete');
    actions[command]();
    changed();
  });

  showEmpty();
  return {
    range,
    select,
    focus() {
      const start = document.createRange();
      start.selectNodeContents(editor.firstElementChild ?? editor);
      start.collapse(true);
      select(start);
    },
    apply(action, value) {
      // Selecting again would cancel a style that was just turned on for the next letters.
      if (document.activeElement !== editor || !editor.contains(getSelection().anchorNode)) select(range());
      document.execCommand('styleWithCSS', false, false);
      actions[action](value);
      changed();
    },
    link(target, url) {
      select(target);
      const anchor = currentElement()?.closest('a');
      if (anchor && editor.contains(anchor)) {
        if (url) anchor.setAttribute('href', url);
        else anchor.replaceWith(...anchor.childNodes);
      } else if (url && target.collapsed) {
        const added = node('a', '', url);
        added.setAttribute('href', url);
        document.execCommand('insertHTML', false, added.outerHTML);
      } else if (url) {
        document.execCommand('createLink', false, url);
      }
      changed();
    },
    state() {
      const selection = getSelection();
      if (!selection.rangeCount || !editor.contains(selection.anchorNode)) return;
      lastRange = selection.getRangeAt(0).cloneRange();
      const element = currentElement();
      const block = element.closest(aligned);
      const sized = element.closest('[style*="font-size"]');
      return {
        pressed: action => {
          const item = currentItem();
          if (action === 'checklist') return Boolean(checkbox(item));
          if (action === 'bullets') return item?.parentElement.nodeName === 'UL' && !checkbox(item);
          if (action === 'numbers') return item?.parentElement.nodeName === 'OL';
          return document.queryCommandState(action);
        },
        paragraph: element.closest('h1,h2,h3')?.nodeName.toLowerCase() ?? 'p',
        fontSize: editor.contains(sized) ? String(parseInt(sized.style.fontSize, 10)) : '',
        align: block?.style.textAlign || 'left',
        link: element.closest('a')?.getAttribute('href') ?? '',
      };
    },
    refresh: workspace => loadedPhotos.refresh(workspace),
    close() {
      lifetime.abort();
      loadedPhotos.close();
      editor.replaceChildren();
    },
  };
}
