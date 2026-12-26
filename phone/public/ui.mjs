export function node(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined && text !== '') element.textContent = text;
  return element;
}

export function icon(name, className = '') {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  svg.setAttribute('class', ('icon ' + className).trim());
  svg.setAttribute('aria-hidden', 'true');
  use.setAttribute('href', '/icons.svg#' + name);
  svg.append(use);
  return svg;
}

export function iconTile(name, tint) {
  const tile = node('span', 'icon-tile');
  tile.dataset.tint = tint;
  tile.append(icon(name));
  return tile;
}

export function sectionHeading(text, iconName, aside) {
  const heading = node('div', 'section-heading');
  const title = node('h2', '', text);
  if (iconName) title.prepend(icon(iconName));
  heading.append(title);
  if (aside) heading.append(aside);
  return heading;
}

export function link(href, className, text) {
  const anchor = node('a', className, text);
  anchor.href = href;
  return anchor;
}

export function emptyCard(text, iconName) {
  const card = node('p', 'card empty-card');
  if (iconName) card.append(icon(iconName));
  card.append(node('span', '', text));
  return card;
}

const format = options => new Intl.DateTimeFormat(undefined, { ...options, timeZone: 'UTC' });
const shortDate = format({ month: 'short', day: 'numeric' });
const longDate = format({ weekday: 'short', month: 'short', day: 'numeric', year: 'numeric' });
const monthName = format({ month: 'short' });

export const shortDay = day => shortDate.format(new Date(day));
export const longDay = day => longDate.format(new Date(day));

export function dateTile(day) {
  const tile = node('span', 'date-tile');
  tile.append(node('span', '', monthName.format(new Date(day))), node('strong', '', String(Number(day.slice(8)))));
  return tile;
}

export function dayIn(timeZone) {
  const values = new Intl.DateTimeFormat('en', {
    timeZone, year: 'numeric', month: '2-digit', day: '2-digit',
  }).formatToParts(new Date());
  const parts = Object.fromEntries(values.map(({ type, value }) => [type, value]));
  return `${parts.year}-${parts.month}-${parts.day}`;
}

export function addDays(day, count) {
  const date = new Date(day + 'T00:00:00Z');
  date.setUTCDate(date.getUTCDate() + count);
  return date.toISOString().slice(0, 10);
}

export function relativeDay(day, today) {
  const days = Math.round((new Date(day) - new Date(today)) / 86400000);
  if (days === 0) return 'Today';
  if (days === 1) return 'Tomorrow';
  if (days > 1) return `In ${days} days`;
  return days === -1 ? '1 day overdue' : `${-days} days overdue`;
}

// Each entry lists title words, then the icon and tint to use. More specific words come first.
const KEYWORDS = [
  [['inbox'], 'inbox', 'violet'],
  [['secret', 'password', 'token', 'login'], 'shield-check', 'blue'],
  [['statement', 'document'], 'file-text', 'blue'],
  [['collection', 'credit', 'debt', 'loan'], 'credit-card', 'amber'],
  [['paternity', 'maternity', 'baby'], 'baby', 'blue'],
  [['donation', 'charity', 'health', 'fitness', 'doctor'], 'heart', 'red'],
  [['christmas', 'holiday'], 'tree-pine', 'green'],
  [['gift', 'birthday'], 'gift', 'red'],
  [['insurance'], 'shield-check', 'green'],
  [['tax'], 'landmark', 'green'],
  [['maintenance', 'repair'], 'wrench', 'amber'],
  [['mortgage', 'rent', 'house', 'home'], 'house', 'violet'],
  [['electric', 'power'], 'zap', 'amber'],
  [['car', 'auto', 'vehicle', 'accident'], 'car', 'blue'],
  [['water', 'sewer'], 'droplet', 'blue'],
  [['internet', 'wifi'], 'wifi', 'blue'],
  [['phone', 'cell'], 'smartphone', 'violet'],
  [['hvac', 'filter', 'furnace'], 'fan', 'blue'],
  [['gas', 'heat'], 'flame', 'amber'],
  [['yard', 'lawn', 'garden', 'leaves'], 'leaf', 'green'],
  [['family', 'kids', 'parents'], 'users', 'violet'],
  [['project', 'experiment'], 'flask-conical', 'amber'],
  [['idea'], 'lightbulb', 'amber'],
  [['shopping', 'errand', 'grocery', 'groceries'], 'shopping-cart', 'green'],
  [['work', 'job', 'career'], 'briefcase', 'blue'],
  [['finance', 'money', 'budget', 'bill', 'bank'], 'wallet', 'green'],
  [['tech', 'computer', 'llm'], 'cpu', 'blue'],
];

export function iconFor(title, fallback, tint) {
  const words = title.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
  const match = KEYWORDS.find(([keys]) => keys.some(key => words.some(word =>
    word === key || word === key + 's' || (key.length >= 4 && word.startsWith(key)))));
  return match ? { icon: match[1], tint: match[2] } : { icon: fallback, tint };
}
