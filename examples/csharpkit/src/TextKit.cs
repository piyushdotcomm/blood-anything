using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;

namespace Demo.Text;

public static class TextKit
{
    public static double Twice(double n)
    {
        return n * 2.0;
    }

    public static double Clamp(double n, double lo, double hi)
    {
        if (n < lo) return lo;
        if (n > hi) return hi;
        return n;
    }

    public static string Slugify(string text)
    {
        string lower = text.Trim().ToLowerInvariant();
        var kept = new List<string>();
        foreach (string part in lower.Split(' '))
        {
            if (part.Length > 0) kept.Add(part);
        }
        return string.Join("-", kept);
    }

    public static int CountWords(string text)
    {
        int count = 0;
        foreach (string part in text.Trim().Split(' '))
        {
            if (part.Length > 0) count++;
        }
        return count;
    }

    public static double[] DoubleAll(double[] xs)
    {
        var output = new double[xs.Length];
        for (int i = 0; i < xs.Length; i++)
        {
            output[i] = xs[i] * 2.0;
        }
        return output;
    }

    public static double ParsePositive(string text)
    {
        string trimmed = text.Trim();
        if (trimmed.Length == 0)
        {
            throw new ArgumentException("empty input");
        }
        if (!double.TryParse(trimmed, NumberStyles.Float, CultureInfo.InvariantCulture, out double value))
        {
            throw new ArgumentException("not a positive number");
        }
        if (double.IsNaN(value) || double.IsInfinity(value) || value <= 0.0)
        {
            throw new ArgumentException("not a positive number");
        }
        return value;
    }
}
