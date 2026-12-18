import type { Item } from './models';

export function numberedChildren(parent: Pick<Item, 'id' | 'kind'>, children: Item[]): Item[] {
  const indexed = [];
  for (const child of children) {
    if (child.parent !== parent.id) return children;
    const number = parent.kind === 'Season' && child.kind === 'Episode'
      ? cardLabels(child, true).number?.slice(1)
      : parent.kind === 'Series' && child.kind === 'Season'
        ? /^Season\s+(\d+)$/i.exec(child.title.trim())?.[1]
        : undefined;
    if (number === undefined || !Number.isSafeInteger(Number(number))) return children;
    indexed.push({ number: Number(number), child });
  }
  return indexed.sort((a, b) => a.number - b.number).map(({ child }) => child);
}

export function cardLabels(item: Item, seasonContext = false): { heading: string; primary: string; number?: string; subtitle: string } {
  if (item.kind !== 'Episode') return { heading: item.title, primary: item.title, subtitle: item.kind === 'Movie' ? String(item.year) : item.meta };

  // Public items currently carry episode numbering only in the catalog subtitle.
  const match = /^(?:(.+) · )?S(\d+)\s*E(\d+)(?: · .*)?$/u.exec(item.meta.trim());
  const episode = match ? `E${match[3].padStart(2, '0')}` : '';
  if (!match) return { heading: 'Episode', primary: 'Episode', subtitle: item.title };
  const number = seasonContext ? episode : `S${match[2].padStart(2, '0')}:${episode}`;
  const primary = seasonContext ? '' : match[1] || '';
  const heading = [primary, number].filter(Boolean).join(' · ');
  return { heading, primary, number, subtitle: item.title };
}
