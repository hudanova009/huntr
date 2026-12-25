/** `base`, or `base-2`, `base-3`, … when it is taken: saving under a used name would replace that entry. */
export function freeName(base: string, taken: string[]): string {
  let name = base;
  for (let n = 2; taken.includes(name); n++) name = `${base}-${n}`;
  return name;
}
