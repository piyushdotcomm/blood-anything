// A small text/number toolkit: the demo unit for Blood-Anything's record â†’ port â†’ replay loop.

export interface User {
  id: number;
  name: string;
  tags: string[];
}

export type Mode = "open" | "closed";

export function double(n: number): number {
  return n * 2;
}

export function clamp(n: number, lo: number, hi: number): number {
  if (n < lo) return lo;
  if (n > hi) return hi;
  return n;
}

export function slugify(text: string): string {
  return text
    .trim()
    .toLowerCase()
    .split(" ")
    .filter((word) => word.length > 0)
    .join("-");
}

export function isBlank(text: string): boolean {
  return text.trim().length === 0;
}

export function parsePositive(text: string): number {
  const trimmed = text.trim();
  if (trimmed.length === 0) {
    throw new Error("empty input");
  }
  const value = Number(trimmed);
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error("not a positive number");
  }
  return value;
}

export function doubleAll(xs: number[]): number[] {
  return xs.map((x) => x * 2);
}

export function firstOrNull(xs: number[]): number | null {
  return xs.length > 0 ? xs[0] : null;
}

export function modeLabel(mode: Mode): string {
  return mode === "open" ? "Open" : "Closed";
}

export function makeUser(id: number, name: string, tags: string[]): User {
  return { id: id, name: name.trim(), tags: tags };
}

export function displayName(user: User): string {
  const trimmed = user.name.trim();
  return trimmed.length === 0 ? "anonymous" : trimmed;
}
