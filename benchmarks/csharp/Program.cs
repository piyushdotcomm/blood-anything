// One program, four modes: hello | int | float | string.
using System;
using System.Text;

public static class Program
{
    static long IntLoop()
    {
        long acc = 0;
        for (long i = 0; i < 50_000_000L; i++)
        {
            acc = (acc * 31 + i) % 1_000_000_007L;
        }
        return acc;
    }

    static long FloatLoop()
    {
        double sum = 0.0;
        for (long i = 0; i < 100_000_000L; i++)
        {
            double denom = (double)(2 * i + 1);
            if (i % 2 == 0) sum += 1.0 / denom;
            else sum -= 1.0 / denom;
        }
        return (long)(sum * 1_000_000.0);
    }

    static long StringScan()
    {
        string pattern = "the quick brown fox jumps over the lazy dog. ";
        var sb = new StringBuilder(pattern.Length * 23302);
        for (int r = 0; r < 23302; r++) sb.Append(pattern);
        string text = sb.ToString();
        long count = 0;
        for (int pass = 0; pass < 50; pass++)
        {
            for (int i = 0; i < text.Length; i++)
            {
                if (text[i] == 'e') count++;
            }
        }
        return count;
    }

    public static void Main(string[] args)
    {
        string mode = args.Length > 0 ? args[0] : "hello";
        switch (mode)
        {
            case "int": Console.WriteLine(IntLoop()); break;
            case "float": Console.WriteLine(FloatLoop()); break;
            case "string": Console.WriteLine(StringScan()); break;
            default: Console.WriteLine("hello"); break;
        }
    }
}
