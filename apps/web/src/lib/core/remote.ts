const controls = 'a[href], button:enabled, input:enabled, select:enabled, summary, textarea:enabled, [tabindex="0"]';
const lastContent = new WeakMap<HTMLElement, WeakRef<HTMLElement>>();
const keys: Record<number, string> = {
  4: 'Back', 23: 'Select', 461: 'Back', 10009: 'Back',
  415: 'MediaPlay', 19: 'MediaPause', 413: 'MediaStop', 417: 'MediaFastForward', 412: 'MediaRewind'
};

export function remoteKey(event: KeyboardEvent) {
  if (event.isComposing || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return '';
  const key = event.key === 'Unidentified' || !event.key ? keys[event.keyCode] : event.key;
  if (key === 'GoBack' || key === 'BrowserBack' || key === 'Escape') return 'Back';
  return key;
}

const smooth = () => matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth';

export function focusControl(element: HTMLElement) {
  element.focus({ preventScroll: true });
  element.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: smooth() });
}

function visible(element: HTMLElement) {
  // Links in closed details still have a box but cannot take focus.
  return !element.closest('[inert], [hidden], details:not([open]) > :not(summary)') && element.getClientRects().length && getComputedStyle(element).visibility === 'visible';
}

export function returnToContent(root: HTMLElement) {
  const previous = lastContent.get(root)?.deref();
  const target = previous && root.contains(previous) && previous.matches(controls) && visible(previous)
    ? previous : root.querySelector<HTMLElement>('main [data-entry], main .card, main [role="alert"] button')
      ?? root.querySelector<HTMLElement>('main button:enabled, main a[href]');
  if (target) focusControl(target);
  return !!target;
}

// Prefer the next control in the same row or column, even when its size differs.
function neighbor(from: HTMLElement, candidates: HTMLElement[], key: string) {
  const start = from.getBoundingClientRect();
  const horizontal = key === 'ArrowLeft' || key === 'ArrowRight';
  let best: HTMLElement | undefined;
  let score = Infinity;
  for (const candidate of candidates) {
    if (candidate === from || !visible(candidate)) continue;
    const rect = candidate.getBoundingClientRect();
    // A button at the end of a field, such as Clear search, is the next step right of it.
    const inside = key === 'ArrowRight' && rect.left > start.left && rect.right <= start.right
      || key === 'ArrowLeft' && start.left > rect.left && start.right <= rect.right;
    const distance = horizontal && inside ? 0 : key === 'ArrowUp' ? start.top - rect.bottom
      : key === 'ArrowDown' ? rect.top - start.bottom
      : key === 'ArrowLeft' ? start.left - rect.right : rect.left - start.right;
    if (distance < -1) continue;
    const offset = horizontal
      ? Math.abs(start.top + start.height / 2 - rect.top - rect.height / 2)
      : Math.abs(start.left + start.width / 2 - rect.left - rect.width / 2);
    const overlap = horizontal ? (start.height + rect.height) / 2 : (start.width + rect.width) / 2;
    if (horizontal && offset >= overlap) continue;
    const cost = distance + offset * .2 + Math.max(0, offset - overlap) * .6;
    if (cost < score) { best = candidate; score = cost; }
  }
  return best;
}

// Read a region that is larger than its frame or the window before leaving it.
function scrollRegion(region: HTMLElement, key: string, horizontal: boolean) {
  const direction = key === 'ArrowUp' || key === 'ArrowLeft' ? -1 : 1;
  const behavior = smooth();
  const [offset, frame, size] = horizontal
    ? [region.scrollLeft, region.clientWidth, region.scrollWidth] : [region.scrollTop, region.clientHeight, region.scrollHeight];
  if (direction < 0 ? offset > 1 : offset + frame < size - 1) {
    const step = direction * frame * .6;
    region.scrollBy({ [horizontal ? 'left' : 'top']: step, behavior });
    return true;
  }
  const rect = region.getBoundingClientRect();
  if (horizontal || rect.height <= innerHeight * .8 || (direction < 0 ? rect.top >= 0 : rect.bottom <= innerHeight)) return false;
  scrollBy({ top: direction * innerHeight * .6, behavior });
  return true;
}

export function moveFocus(key: string, root: HTMLElement) {
  const active = document.activeElement;
  const horizontal = key === 'ArrowLeft' || key === 'ArrowRight';
  if (active instanceof HTMLTextAreaElement || (active instanceof HTMLElement && active.isContentEditable)) return false;
  if (active instanceof HTMLSelectElement && (active.multiple || active.size > 1 || (CSS.supports('selector(:open)') && active.matches(':open')))) return false;
  if (active instanceof HTMLInputElement && active.type === 'search' && horizontal) {
    const boundary = key === 'ArrowLeft' ? 0 : active.value.length;
    if (active.selectionStart !== boundary || active.selectionEnd !== boundary) return false;
  }
  if (active instanceof HTMLInputElement && (
    (horizontal && !['checkbox', 'radio', 'search'].includes(active.type)) ||
    (!horizontal && ['date', 'number', 'time'].includes(active.type))
  )) return false;
  if (active instanceof HTMLElement && active.matches('[role="region"][tabindex="0"]') && scrollRegion(active, key, horizontal)) return true;
  const candidates = Array.from(root.querySelectorAll<HTMLElement>(controls));
  if (!(active instanceof HTMLElement) || !active.matches(controls) || !root.contains(active)) {
    const first = candidates.find(el => el.matches('[data-entry], .card') && visible(el))
      ?? candidates.find(el => visible(el));
    if (first) focusControl(first);
    return !!first;
  }

  const rail = active.closest('[data-rail]');
  const bottomBar = matchMedia('(max-width: 44rem)').matches;
  const shelf = active.closest('.poster-row');
  const fromBar = active.closest('[data-destinations]');
  if (!bottomBar && rail && key === 'ArrowRight' && returnToContent(root)) return true;
  if (bottomBar && fromBar && key === 'ArrowUp' && returnToContent(root)) return true;
  const choices = candidates.filter(el => {
    if (el.closest('[data-scroll-buttons]') || (horizontal && el.hasAttribute('data-vertical'))) return false;
    if (horizontal && shelf) return shelf.contains(el);
    if (!horizontal && el.closest('.poster-row')) {
      const rect = el.getBoundingClientRect();
      const frame = el.parentElement!.getBoundingClientRect();
      return rect.left >= frame.left && rect.left + rect.width / 2 < frame.right;
    }
    if (!bottomBar && !!rail !== !!el.closest('[data-rail]')) return false;
    if (bottomBar && !fromBar && el.closest('[data-destinations]')) return false;
    return true;
  });
  let target = neighbor(active, choices, key);
  if (!target && key === 'ArrowLeft' && !rail && !bottomBar) {
    target = root.querySelector<HTMLElement>('[data-destinations] [aria-current]') ?? root.querySelector<HTMLElement>('[data-destinations] a') ?? undefined;
  }
  if (!target && key === 'ArrowDown' && bottomBar && !fromBar) {
    target = root.querySelector<HTMLElement>('[data-destinations] [aria-current]') ?? root.querySelector<HTMLElement>('[data-destinations] a') ?? undefined;
  }
  if (!target) return horizontal;
  if (!rail && target.closest('[data-rail]')) lastContent.set(root, new WeakRef(active));
  focusControl(target);
  return true;
}

export function selectControl(key: string, active: Element | null) {
  if (!(active instanceof HTMLElement) || !active.matches(controls)) return false;
  if (key === 'Select' || (key === 'Enter' && active.matches('input[type="checkbox"], input[type="radio"]'))) {
    if (active instanceof HTMLSelectElement && active.showPicker && navigator.userActivation?.isActive) active.showPicker();
    else active.click();
    return true;
  }
  return false;
}
