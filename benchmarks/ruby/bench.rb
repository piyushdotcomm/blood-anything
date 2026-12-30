# One program, four modes: hello | int | float | string.
def int_loop
  i = 0
  acc = 0
  while i < 50_000_000
    acc = (acc * 31 + i) % 1_000_000_007
    i += 1
  end
  acc
end

def float_loop
  i = 0
  total = 0.0
  while i < 100_000_000
    denom = (2 * i + 1).to_f
    if i.even?
      total += 1.0 / denom
    else
      total -= 1.0 / denom
    end
    i += 1
  end
  (total * 1_000_000.0).to_i
end

def string_scan
  pattern = "the quick brown fox jumps over the lazy dog. "
  text = pattern * 23302
  len = text.bytesize
  count = 0
  50.times do
    i = 0
    while i < len
      count += 1 if text.getbyte(i) == 101
      i += 1
    end
  end
  count
end

mode = ARGV[0] || "hello"
case mode
when "int" then puts int_loop
when "float" then puts float_loop
when "string" then puts string_scan
else puts "hello"
end
