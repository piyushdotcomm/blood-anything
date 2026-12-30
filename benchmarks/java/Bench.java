// One program, four modes: hello | int | float | string.
public class Bench {
    static long intLoop() {
        long acc = 0;
        for (long i = 0; i < 50_000_000L; i++) {
            acc = (acc * 31 + i) % 1_000_000_007L;
        }
        return acc;
    }

    static long floatLoop() {
        double sum = 0.0;
        for (long i = 0; i < 100_000_000L; i++) {
            double denom = (double) (2 * i + 1);
            if (i % 2 == 0) sum += 1.0 / denom;
            else sum -= 1.0 / denom;
        }
        return (long) (sum * 1_000_000.0);
    }

    static long stringScan() {
        String pattern = "the quick brown fox jumps over the lazy dog. ";
        StringBuilder sb = new StringBuilder(pattern.length() * 23302);
        for (int r = 0; r < 23302; r++) sb.append(pattern);
        String text = sb.toString();
        long count = 0;
        for (int pass = 0; pass < 50; pass++) {
            for (int i = 0; i < text.length(); i++) {
                if (text.charAt(i) == 'e') count++;
            }
        }
        return count;
    }

    public static void main(String[] args) {
        String mode = args.length > 0 ? args[0] : "hello";
        switch (mode) {
            case "int" -> System.out.println(intLoop());
            case "float" -> System.out.println(floatLoop());
            case "string" -> System.out.println(stringScan());
            default -> System.out.println("hello");
        }
    }
}
