// One program, four modes: hello | int | float | string.
const mode = process.argv[2] ?? "hello";

function intLoop() {
  let acc = 0;
  for (let i = 0; i < 50000000; i++) {
    acc = (acc * 31 + i) % 1000000007;
  }
  return acc;
}

function floatLoop() {
  let sum = 0.0;
  for (let i = 0; i < 100000000; i++) {
    const denom = 2 * i + 1;
    if (i % 2 === 0) sum += 1.0 / denom;
    else sum -= 1.0 / denom;
  }
  return Math.trunc(sum * 1000000.0);
}

function stringScan() {
  const pattern = "the quick brown fox jumps over the lazy dog. ";
  const text = pattern.repeat(23302);
  let count = 0;
  for (let pass = 0; pass < 50; pass++) {
    for (let i = 0; i < text.length; i++) {
      if (text.charCodeAt(i) === 101) count++;
    }
  }
  return count;
}

if (mode === "int") console.log(intLoop());
else if (mode === "float") console.log(floatLoop());
else if (mode === "string") console.log(stringScan());
else console.log("hello");
