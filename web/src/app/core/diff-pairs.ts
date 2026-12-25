import { DiffLine } from '../api/huntr-api';

export interface DiffPair {
  left: DiffLine | null;
  right: DiffLine | null;
}

/** Lines side by side: removed ones left, added ones right, unchanged ones on both. */
export function toPairs(lines: DiffLine[]): DiffPair[] {
  const pairs: DiffPair[] = [];
  let removed: DiffLine[] = [];
  let added: DiffLine[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(removed.length, added.length); i++) {
      pairs.push({ left: removed[i] ?? null, right: added[i] ?? null });
    }
    removed = [];
    added = [];
  };
  for (const line of lines) {
    if (line.kind === 'delete') removed.push(line);
    else if (line.kind === 'insert') added.push(line);
    else {
      flush();
      pairs.push({ left: line, right: line });
    }
  }
  flush();
  return pairs;
}

export type DiffRow = DiffPair | { skipped: number };

const AROUND = 3;

/** Replaces long unchanged parts with their number of lines. */
export function foldUnchanged(pairs: DiffPair[]): DiffRow[] {
  const changed = pairs.map((p) => p.left !== p.right);
  const keep = pairs.map((_, i) => changed.slice(Math.max(0, i - AROUND), i + AROUND + 1).includes(true));
  const rows: DiffRow[] = [];
  for (let i = 0; i < pairs.length; ) {
    if (keep[i]) {
      rows.push(pairs[i++]);
      continue;
    }
    let end = i;
    while (end < pairs.length && !keep[end]) end++;
    if (end - i === 1) rows.push(pairs[i]);
    else rows.push({ skipped: end - i });
    i = end;
  }
  return rows;
}
