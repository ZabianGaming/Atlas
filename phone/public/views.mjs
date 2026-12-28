import { dayIn, longDay } from './ui.mjs';

const titles = { today: 'Today', calendar: 'Calendar', lists: 'Lists', recurring: 'Recurring' };
const requested = new URLSearchParams(location.search).get('view');

export const view = Object.hasOwn(titles, requested) ? requested : 'today';

document.body.dataset.view = view;
document.title = 'Atlas ' + titles[view];
document.getElementById('page-title').textContent = titles[view];
document.getElementById(view + '-link').setAttribute('aria-current', 'page');
document.getElementById('calendar-sign-in').href = '/sign-in?return=' + view;
if (view === 'today') {
  document.getElementById('page-date').textContent = longDay(dayIn());
  // The banner scrolls away under the title, which gets a plain background meanwhile.
  const header = document.querySelector('.page-header');
  const content = document.querySelector('.page-content');
  const shade = () => {
    const distance = parseFloat(getComputedStyle(content, '::before').height) - header.offsetHeight;
    header.style.setProperty('--shade', Math.min(1, Math.max(0, content.scrollTop / Math.max(1, distance))));
  };
  content.addEventListener('scroll', shade, { passive: true });
  shade();
}
// Only the events scroll there, so waiting changes can't push them off the screen.
if (view === 'calendar') document.getElementById('content-scroll').prepend(document.getElementById('calendar-outbox'));
for (const section of document.querySelectorAll('[data-views]')) {
  section.hidden = !section.dataset.views.split(' ').includes(view);
}

export function showSynced(syncedAt) {
  document.getElementById('synced-at').textContent = syncedAt
    ? 'Desktop data from ' + new Date(syncedAt).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
    : '';
}
