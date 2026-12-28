/**
 * Keeps the whole screen from moving when a finger drags something that can't scroll that way. iOS
 * would otherwise pull the page itself along, with its header and tabs.
 */
let start;

document.addEventListener('touchstart', event => {
  start = event.touches.length === 1 ? event.touches[0] : undefined;
}, { passive: true });

document.addEventListener('touchmove', event => {
  if (!start || !event.cancelable || event.touches.length > 1 || window.visualViewport?.scale > 1.01) return;
  const across = event.touches[0].clientX - start.clientX;
  const down = event.touches[0].clientY - start.clientY;
  if (Math.abs(down) <= Math.abs(across)) return;
  // Dragging inside the field being edited moves its cursor.
  if (document.activeElement !== document.body && document.activeElement?.matches('input, textarea, [contenteditable]')
    && document.activeElement.contains(event.target)) return;
  for (let area = event.target; area; area = area.parentElement) {
    if (!['auto', 'scroll'].includes(getComputedStyle(area).overflowY)) continue;
    if (down > 0 ? area.scrollTop > 0 : area.scrollTop + area.clientHeight < area.scrollHeight - 1) return;
  }
  event.preventDefault();
}, { passive: false });
