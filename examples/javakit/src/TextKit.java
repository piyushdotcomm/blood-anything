import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

public class TextKit {
    public static double twice(double n) {
        return n * 2.0;
    }

    public static double clamp(double n, double lo, double hi) {
        if (n < lo) return lo;
        if (n > hi) return hi;
        return n;
    }

    public static String slugify(String text) {
        String trimmed = text.trim().toLowerCase(Locale.ROOT);
        String[] parts = trimmed.split(" ");
        List<String> kept = new ArrayList<>();
        for (String part : parts) {
            if (!part.isEmpty()) {
                kept.add(part);
            }
        }
        return String.join("-", kept);
    }

    public static int countWords(String text) {
        String trimmed = text.trim();
        if (trimmed.isEmpty()) {
            return 0;
        }
        String[] parts = trimmed.split(" ");
        int count = 0;
        for (String part : parts) {
            if (!part.isEmpty()) {
                count++;
            }
        }
        return count;
    }

    public static double[] doubleAll(double[] xs) {
        double[] out = new double[xs.length];
        for (int i = 0; i < xs.length; i++) {
            out[i] = xs[i] * 2.0;
        }
        return out;
    }

    public static double parsePositive(String text) {
        String trimmed = text.trim();
        if (trimmed.isEmpty()) {
            throw new IllegalArgumentException("empty input");
        }
        double value;
        try {
            value = Double.parseDouble(trimmed);
        } catch (NumberFormatException e) {
            throw new IllegalArgumentException("not a positive number");
        }
        if (Double.isNaN(value) || Double.isInfinite(value) || value <= 0.0) {
            throw new IllegalArgumentException("not a positive number");
        }
        return value;
    }
}
