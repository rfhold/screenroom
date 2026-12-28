import type { PageSnapshot } from './pagination';
import type { PersonCredit } from './models';

const people = new Map<string, PersonCredit>();
export function rememberPerson(person: PersonCredit) {
  people.delete(person.id);
  people.set(person.id, person);
  if (people.size > 32) people.delete(people.keys().next().value!);
}
export function rememberedPerson(id: string) { return people.get(id); }
const pages = new Map<string, PageSnapshot<{ id: string }>>();
export function invalidatePages() { pages.clear(); }
const positions = new Map<string, {
  x: number;
  y: number;
  focus?: string;
  shelves: Map<string, number>;
  filters: boolean;
  width: number;
  height: number;
}>();
let restoring = '';
let enterContent = false;
export function savePages<T extends { id: string }>(key: string, value: PageSnapshot<T>) {
  pages.delete(key);
  if (value.entries.length > 1000) return;
  pages.set(key, value);
  while (pages.size > 8) pages.delete(pages.keys().next().value!);
}
export function visiblePages<T extends { id: string }>(key: string) {
  return pages.get(key) as PageSnapshot<T> | undefined;
}
export function savedPages<T extends { id: string }>(key: string, viewKey = key): PageSnapshot<T> | undefined {
  return restoring === viewKey ? visiblePages<T>(key) : undefined;
}
export function rememberView(key: string) {
  const element = document.activeElement;
  const shelf = element?.closest<HTMLElement>('[data-view]')?.dataset.view;
  const root = shelf ? `[data-view="${CSS.escape(shelf)}"]` : element?.closest('main') ? 'main' : 'aside';
  const focus = element instanceof HTMLAnchorElement ? `${root} a[href="${CSS.escape(element.getAttribute('href') ?? '')}"]`
    : element instanceof HTMLInputElement && element.type === 'search' ? 'input[type="search"]'
    : element instanceof HTMLButtonElement && element.dataset.action ? `button[data-action="${CSS.escape(element.dataset.action)}"]` : undefined;
  const shelves = new Map<string, number>();
  for (const row of document.querySelectorAll<HTMLElement>('[data-view]')) {
    const offset = row.querySelector('.poster-row')?.scrollLeft;
    if (offset) shelves.set(row.dataset.view!, offset);
  }
  positions.delete(key);
  positions.set(key, { x: scrollX, y: scrollY, focus, shelves, filters: !!document.getElementById('search-settings'), width: innerWidth, height: innerHeight });
  while (positions.size > 32) positions.delete(positions.keys().next().value!);
}
export function restoreView(key: string, popstate: boolean, keyboard = false) {
  restoring = popstate ? key : '';
  enterContent = keyboard;
}
export function restoreFilters() { return !!positions.get(restoring)?.filters; }
export function returning(key: string) { return restoring === key && positions.has(key); }
export function viewReady(key: string) {
  const position = restoring === key ? positions.get(key) : undefined;
  restoring = '';
  const focusFirst = enterContent;
  enterContent = false;
  if (document.querySelector('dialog[open]')) return;
  if (position) {
    for (const [row, offset] of position.shelves) {
      const shelf = document.querySelector(`[data-view="${CSS.escape(row)}"] .poster-row`);
      if (shelf) shelf.scrollLeft = offset;
    }
    const target = position.focus && document.querySelector<HTMLElement>(position.focus);
    (target || document.getElementById('main'))?.focus({ preventScroll: true });
    window.scrollTo(position.x, position.y);
    if (target && (position.width !== innerWidth || position.height !== innerHeight)) {
      target.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    }
  } else if (focusFirst && !document.activeElement?.closest('main')) {
    document.querySelector<HTMLElement>('main [data-entry], main .card, main [role="alert"] button')?.focus();
  }
}
export function clearViews() { pages.clear(); people.clear(); positions.clear(); restoring = ''; enterContent = false; }
