// A tiny text toolkit in plain JavaScript with JSDoc types: the unit the demo
// CLI `textcli` calls. Blood-Anything reads the types from the JSDoc tags.

/**
 * Lowercase the words and join them with hyphens.
 * @param {string} text
 * @returns {string}
 */
export function slugify(text) {
  return text
    .trim()
    .toLowerCase()
    .split(" ")
    .filter((word) => word.length > 0)
    .join("-");
}

/**
 * Count the space-separated words.
 * @param {string} text
 * @returns {number}
 */
export function countWords(text) {
  const trimmed = text.trim();
  if (trimmed.length === 0) return 0;
  return trimmed.split(" ").filter((word) => word.length > 0).length;
}
