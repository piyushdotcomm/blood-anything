# A small text/number toolkit: the demo unit for Blood-Anything with a Ruby source.

# @param n [Float]
# @return [Float]
def twice(n)
  n * 2.0
end

# @param n [Float]
# @param lo [Float]
# @param hi [Float]
# @return [Float]
def clamp(n, lo, hi)
  return lo if n < lo
  return hi if n > hi

  n
end

# @param text [String]
# @return [String]
def slugify(text)
  words = text.strip.downcase.split(/ +/).reject(&:empty?)
  words.join("-")
end

# @param text [String]
# @return [Integer]
def count_words(text)
  words = text.strip.split(/ +/).reject(&:empty?)
  words.length
end

# @param xs [Array<Float>]
# @return [Array<Float>]
def double_all(xs)
  xs.map { |x| x * 2.0 }
end

# @param text [String]
# @return [Float]
def parse_positive(text)
  trimmed = text.strip
  raise ArgumentError, "empty input" if trimmed.empty?

  begin
    value = Float(trimmed)
  rescue ArgumentError
    raise ArgumentError, "not a positive number"
  end
  raise ArgumentError, "not a positive number" unless value.finite? && value > 0

  value
end
