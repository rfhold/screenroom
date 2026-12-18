const colors = ['#5593af', '#b76b54', '#9370b2', '#679b84', '#ad7a59', '#657ac2', '#ad5b7a'];

export function coverColor(id: string) {
  let hash = 0;
  for (const char of id) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return colors[hash % colors.length];
}
