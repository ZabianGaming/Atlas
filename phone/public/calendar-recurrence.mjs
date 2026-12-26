const element = id => document.getElementById(id);
const weekdays = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const frequency = element('event-frequency');
const month = element('event-month');
const endMode = element('event-end-mode');
const monthMode = element('event-month-mode');
const enabled = element('event-repeat-toggle');
const date = element('edit-event-date');
const dayOfWeek = element('event-month-weekday');
const repeatFields = element('event-repeat-fields');
const dayChecks = [];

function addOption(select, value, label) {
  const option = document.createElement('option');
  option.value = value;
  option.textContent = label;
  select.append(option);
}

function showRepeatFields() {
  const kind = frequency.value;
  repeatFields.hidden = !enabled.checked;
  element('event-weekdays').hidden = kind !== 'weekly';
  element('event-month-field').hidden = kind !== 'yearly';
  element('event-monthly-pattern').hidden = kind !== 'yearly' && kind !== 'monthly';
  element('event-month-day-field').hidden = monthMode.value !== 'day';
  element('event-ordinal-fields').hidden = monthMode.value !== 'weekday';
  element('event-until-field').hidden = endMode.value !== 'on';
  element('event-count-field').hidden = endMode.value !== 'after';
  element('event-until').min = date.value;
  for (const control of repeatFields.querySelectorAll('input, select')) {
    control.disabled = Boolean(control.closest('[hidden]'));
  }
}

export function startRecurrenceForm() {
  const formatter = new Intl.DateTimeFormat(undefined, { month: 'long', timeZone: 'UTC' });
  for (let index = 0; index < 12; index++) {
    addOption(month, index + 1, formatter.format(new Date(Date.UTC(2000, index, 1))));
  }
  weekdays.forEach(day => {
    addOption(dayOfWeek, day, day);
    const label = document.createElement('label');
    const checkbox = document.createElement('input');
    checkbox.type = 'checkbox';
    label.append(checkbox, day);
    dayChecks.push(checkbox);
    element('event-weekdays').append(label);
  });
  for (const control of [enabled, frequency, monthMode, endMode, date]) {
    control.addEventListener('change', showRepeatFields);
  }
}

export function loadRecurrence(rule, day) {
  const weekday = (new Date(day + 'T00:00:00Z').getUTCDay() + 6) % 7;
  const pattern = rule?.pattern ?? 'daily';
  frequency.value = typeof pattern === 'string' ? pattern : Object.keys(pattern)[0];
  enabled.checked = Boolean(rule);
  element('event-interval').value = rule?.interval ?? 1;
  const days = pattern.weekly?.days ?? (1 << weekday);
  dayChecks.forEach((checkbox, index) => { checkbox.checked = Boolean(days & (1 << index)); });
  const on = pattern.monthly?.on ?? pattern.yearly?.on;
  monthMode.value = on?.weekday ? 'weekday' : 'day';
  month.value = pattern.yearly?.month ?? Number(day.slice(5, 7));
  element('event-month-day').value = on?.day ?? Number(day.slice(8));
  element('event-ordinal').value = on?.weekday?.ordinal ?? 1;
  dayOfWeek.value = on?.weekday?.day ?? weekdays[weekday];
  const end = rule?.end ?? 'never';
  endMode.value = typeof end === 'string' ? end : Object.keys(end)[0];
  element('event-until').value = end.on ?? day;
  element('event-count').value = end.after ?? 10;
  showRepeatFields();
}

export function readRecurrence(day) {
  if (!enabled.checked) return null;
  const number = id => element(id).valueAsNumber;
  const kind = frequency.value;
  const days = dayChecks.reduce((mask, checkbox, index) => mask | (checkbox.checked ? 1 << index : 0), 0);
  if (kind === 'weekly' && !days) throw new Error('Select at least one weekday.');
  const on = monthMode.value === 'day'
    ? { day: number('event-month-day') }
    : { weekday: { ordinal: Number(element('event-ordinal').value), day: dayOfWeek.value } };
  const selectedMonth = Number(month.value);
  if (kind === 'yearly' && on.day > new Date(Date.UTC(2000, selectedMonth, 0)).getUTCDate()) {
    throw new Error('That day does not occur in the selected month.');
  }
  const patterns = { daily: 'daily', weekly: { weekly: { days } },
    monthly: { monthly: { on } }, yearly: { yearly: { month: selectedMonth, on } } };
  const end = endMode.value === 'never' ? 'never' : endMode.value === 'on'
    ? { on: element('event-until').value } : { after: number('event-count') };
  return { start: day, interval: number('event-interval'), pattern: patterns[kind], end };
}
