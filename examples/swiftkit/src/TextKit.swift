// A small text/number toolkit: the demo unit for Blood-Anything with a Swift source.
import Foundation

struct UnitError: Error, CustomStringConvertible {
    let message: String
    var description: String { message }
}

func twice(_ n: Double) -> Double {
    return n * 2.0
}

func clamp(_ n: Double, _ lo: Double, _ hi: Double) -> Double {
    if n < lo { return lo }
    if n > hi { return hi }
    return n
}

func slugify(_ text: String) -> String {
    let words = text.trimmingCharacters(in: .whitespacesAndNewlines).lowercased().split(separator: " ")
    return words.joined(separator: "-")
}

func count_words(_ text: String) -> Int {
    let words = text.trimmingCharacters(in: .whitespacesAndNewlines).split(separator: " ")
    return words.count
}

func double_all(_ xs: [Double]) -> [Double] {
    return xs.map { $0 * 2.0 }
}

func parse_positive(_ text: String) throws -> Double {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty {
        throw UnitError(message: "empty input")
    }
    guard let value = Double(trimmed), value.isFinite, value > 0 else {
        throw UnitError(message: "not a positive number")
    }
    return value
}
