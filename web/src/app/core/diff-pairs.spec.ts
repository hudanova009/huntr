import { DiffLine } from '../api/haven-api';
import { foldUnchanged, toPairs } from './diff-pairs';

const line = (kind: DiffLine['kind'], text: string): DiffLine => ({ kind, text });

describe('toPairs', () => {
  it('puts removed and added lines side by side', () => {
    const [a, b, c] = [line('delete', 'a'), line('delete', 'b'), line('insert', 'c')];
    const pairs = toPairs([line('context', 'x'), a, b, c, line('context', 'y')]);
    expect(pairs.length).toBe(4);
    expect(pairs[1]).toEqual({ left: a, right: c });
    expect(pairs[2]).toEqual({ left: b, right: null });
  });
});

describe('foldUnchanged', () => {
  const file = (n: number) => Array.from({ length: n }, (_, i) => line('context', `baris ${i + 1}`));

  it('keeps three lines around a change and counts the rest', () => {
    const rows = foldUnchanged(toPairs([...file(20), line('delete', 'x'), ...file(30)]));
    expect(rows[0]).toEqual({ skipped: 17 });
    expect(rows.length).toBe(1 + 3 + 1 + 3 + 1);
    expect(rows.at(-1)).toEqual({ skipped: 27 });
  });

  it('does not fold away a single line', () => {
    const rows = foldUnchanged(toPairs([...file(4), line('delete', 'x')]));
    expect(rows.some((r) => 'skipped' in r)).toBe(false);
  });

  it('keeps the lines between two changes that are close', () => {
    const rows = foldUnchanged(toPairs([line('delete', 'x'), ...file(6), line('insert', 'y')]));
    expect(rows.length).toBe(8);
  });
});
