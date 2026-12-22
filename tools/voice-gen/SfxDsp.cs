// VISF+ - small DSP helpers for generate-sfx.ps1 (compiled with Add-Type).
using System;
using System.Collections.Generic;

public static class SfxDsp
{
    public const int Rate = 22050;

    public static double[] ToSamples(byte[] pcm)
    {
        int n = pcm.Length / 2;
        double[] s = new double[n];
        for (int i = 0; i < n; i++) s[i] = BitConverter.ToInt16(pcm, i * 2);
        return s;
    }

    // The sound-effect API answers in stereo: left and right sample by turns. Read as mono
    // (as ToSamples does) a recording plays at half speed, an octave too low. This turns such
    // a signal, or a single sound cut out of it, into mono at the true speed: the mean of each
    // left/right pair.
    public static double[] PairsToMono(double[] s)
    {
        var o = new double[s.Length / 2];
        for (int i = 0; i < o.Length; i++) o[i] = (s[2 * i] + s[2 * i + 1]) * 0.5;
        return o;
    }

    public static double Rms(double[] s)
    {
        if (s.Length == 0) return 0;
        double sum = 0;
        for (int i = 0; i < s.Length; i++) sum += s[i] * s[i];
        return Math.Sqrt(sum / s.Length);
    }

    public static double Peak(double[] s)
    {
        double p = 0;
        for (int i = 0; i < s.Length; i++) { double a = Math.Abs(s[i]); if (a > p) p = a; }
        return p;
    }

    // RMS envelope in windows of `winMs`.
    public static double[] Envelope(double[] s, int winMs)
    {
        int w = Math.Max(1, Rate * winMs / 1000);
        int n = s.Length / w;
        double[] e = new double[n];
        for (int k = 0; k < n; k++)
        {
            double sum = 0;
            for (int i = k * w; i < (k + 1) * w; i++) sum += s[i] * s[i];
            e[k] = Math.Sqrt(sum / w);
        }
        return e;
    }

    // Sound events per second: local maxima of the 20 ms envelope that stand out from the level
    // 60 ms before them and are at least `minGapMs` apart.
    public static double EventRate(double[] s, int minGapMs)
    {
        double[] e = Envelope(s, 20);
        if (e.Length < 8) return 0;
        double mean = 0;
        for (int i = 0; i < e.Length; i++) mean += e[i];
        mean /= e.Length;
        int gap = Math.Max(1, minGapMs / 20);
        int last = -gap, count = 0;
        for (int i = 3; i < e.Length - 1; i++)
        {
            bool top = e[i] >= e[i - 1] && e[i] > e[i + 1];
            bool rise = e[i] > 1.6 * Math.Max(e[i - 3], 1.0) && e[i] > 0.9 * mean;
            if (top && rise && i - last >= gap) { count++; last = i; }
        }
        return count / (s.Length / (double)Rate);
    }

    // Longest stretch (s) whose 20 ms envelope stays below `frac` of the clip's RMS.
    public static double LongestQuiet(double[] s, double frac)
    {
        double[] e = Envelope(s, 20);
        double thr = Rms(s) * frac;
        int best = 0, run = 0;
        for (int i = 0; i < e.Length; i++) { if (e[i] < thr) { run++; if (run > best) best = run; } else run = 0; }
        return best * 0.02;
    }

    // Seamless loop: the last `fadeMs` are blended (equal power) into the first `fadeMs`, so the
    // sample after the end is the natural continuation of the start. The result is `fadeMs` shorter.
    public static double[] MakeLoop(double[] s, int fadeMs)
    {
        int f = Math.Min(Rate * fadeMs / 1000, s.Length / 4);
        int n = s.Length - f;
        double[] o = new double[n];
        Array.Copy(s, o, n);
        for (int i = 0; i < f; i++)
        {
            double t = (i + 0.5) / f;
            double gin = Math.Sin(t * Math.PI / 2), gout = Math.Cos(t * Math.PI / 2);
            o[i] = s[i] * gin + s[n + i] * gout;
        }
        return o;
    }

    // One sound event out of a one-shot recording: from `preMs` before the point where it first
    // reaches `onsetFrac` of its peak to where it has died away below `endFrac` of the peak (at
    // most `maxMs`), with a short fade-in and a fade-out of `fadeOutMs`. Null if silent.
    public static double[] CutHit(double[] s, int maxMs, double onsetFrac, int preMs, double endFrac, int fadeOutMs)
    {
        double peak = Peak(s);
        if (peak < 200) return null;
        int at = 0;
        for (int i = 0; i < s.Length; i++) if (Math.Abs(s[i]) >= onsetFrac * peak) { at = i; break; }
        int start = Math.Max(0, at - Rate * preMs / 1000);
        int max = Math.Min(s.Length - start, Rate * maxMs / 1000);
        // End: first 15 ms window (after 60 ms) that is below `endFrac` of the peak.
        int w = Rate * 15 / 1000, len = max;
        for (int k = Rate * 60 / 1000; k + w <= max; k += w)
        {
            double m = 0;
            for (int i = 0; i < w; i++) m = Math.Max(m, Math.Abs(s[start + k + i]));
            if (m < endFrac * peak) { len = k + w; break; }
        }
        double[] o = new double[len];
        Array.Copy(s, start, o, 0, len);
        int fin = Math.Min(Rate * 2 / 1000, len / 4), fout = Math.Min(Rate * fadeOutMs / 1000, len / 2);
        for (int i = 0; i < fin; i++) o[i] *= (double)i / fin;
        for (int i = 0; i < fout; i++) o[len - 1 - i] *= (double)i / fout;
        double p = Peak(o);
        for (int i = 0; i < len; i++) o[i] = o[i] / p;   // normalized to +-1
        return o;
    }

    // Every sound event of a longer recording (a row of slaps, a row of slurps), each cut out
    // like `CutHit`: an event starts where the signal reaches `onsetFrac` of the recording's peak
    // after at least `minGapMs` since the previous start; it ends before the next event, when it
    // has died away, or after `maxMs`. Events weaker than 40 % of the peak or shorter than
    // `minMs` are dropped. Each event is normalized to +-1.
    public static double[][] SliceHits(double[] s, int minGapMs, int maxMs, int minMs, double onsetFrac, int preMs, double endFrac, int fadeOutMs)
    {
        List<double[]> hits = new List<double[]>();
        double peak = Peak(s);
        if (peak < 200) return hits.ToArray();
        int minGap = Rate * minGapMs / 1000, pre = Rate * preMs / 1000;
        List<int> starts = new List<int>();
        int last = -minGap;
        // A start needs quiet before it: the 30 ms before must stay below half the trigger level.
        int look = Rate * 30 / 1000;
        for (int i = 0; i < s.Length; i++)
        {
            if (Math.Abs(s[i]) < onsetFrac * peak || i - last < minGap) continue;
            double before = 0;
            for (int j = Math.Max(0, i - look - pre); j < i - pre; j++) before = Math.Max(before, Math.Abs(s[j]));
            if (starts.Count > 0 && before > 0.5 * onsetFrac * peak) continue;
            starts.Add(Math.Max(0, i - pre));
            last = i;
        }
        for (int n = 0; n < starts.Count; n++)
        {
            int start = starts[n];
            int limit = n + 1 < starts.Count ? starts[n + 1] - Rate * 3 / 1000 : s.Length;
            int max = Math.Min(limit - start, Rate * maxMs / 1000);
            if (max < Rate * minMs / 1000) continue;
            double local = 0;
            for (int i = 0; i < max; i++) local = Math.Max(local, Math.Abs(s[start + i]));
            if (local < 0.4 * peak) continue;
            int w = Rate * 15 / 1000, len = max;
            for (int k = Rate * 60 / 1000; k + w <= max; k += w)
            {
                double m = 0;
                for (int i = 0; i < w; i++) m = Math.Max(m, Math.Abs(s[start + k + i]));
                if (m < endFrac * local) { len = k + w; break; }
            }
            if (len < Rate * minMs / 1000) continue;
            double[] o = new double[len];
            Array.Copy(s, start, o, 0, len);
            int fin = Math.Min(Rate * 2 / 1000, len / 4), fout = Math.Min(Rate * fadeOutMs / 1000, len / 2);
            for (int i = 0; i < fin; i++) o[i] *= (double)i / fin;
            for (int i = 0; i < fout; i++) o[len - 1 - i] *= (double)i / fout;
            double p = Peak(o);
            if (p <= 0) continue;
            for (int i = 0; i < len; i++) o[i] = o[i] / p;
            hits.Add(o);
        }
        return hits.ToArray();
    }

    // Time (ms) from a hit's loudest sample until it stays below 10 % of that level: a click is
    // over in a few ms, a slap on skin rings for tens of ms.
    public static double DecayMs(double[] hit)
    {
        int at = 0; double peak = 0;
        for (int i = 0; i < hit.Length; i++) { double a = Math.Abs(hit[i]); if (a > peak) { peak = a; at = i; } }
        int lastLoud = at;
        for (int i = at; i < hit.Length; i++) if (Math.Abs(hit[i]) >= 0.1 * peak) lastLoud = i;
        return 1000.0 * (lastLoud - at) / Rate;
    }

    // Rough pitch of a noise burst (Hz) from its zero crossings in the 60 ms after the start:
    // dull thuds are low, skin slaps sit in the low kHz, clicks and ticks are high.
    public static double ZcFreq(double[] hit)
    {
        int n = Math.Min(hit.Length, Rate * 60 / 1000), zc = 0;
        for (int i = 1; i < n; i++) if ((hit[i - 1] < 0) != (hit[i] < 0)) zc++;
        return n > 1 ? zc * (double)Rate / (2.0 * n) : 0;
    }

    // How much of a hit's energy sits in its first 120 ms (a clean slap is close to 1).
    public static double Punch(double[] hit)
    {
        int head = Math.Min(hit.Length, Rate * 120 / 1000);
        double a = 0, b = 0;
        for (int i = 0; i < hit.Length; i++) { double v = hit[i] * hit[i]; b += v; if (i < head) a += v; }
        return b > 0 ? a / b : 0;
    }

    // A loop of `beats` hits at `perSecond`: hits are picked from `hits` without repeating one
    // back to back, with a small level and timing variation; tails wrap around the loop end.
    public static double[] BuildBeatLoop(double[][] hits, int beats, double perSecond, int seed, double jitterFrac)
    {
        Random r = new Random(seed);
        int period = (int)Math.Round(Rate / perSecond);
        int n = period * beats;
        double[] o = new double[n];
        int prev = -1;
        for (int b = 0; b < beats; b++)
        {
            int pick = r.Next(hits.Length);
            if (hits.Length > 1 && pick == prev) pick = (pick + 1 + r.Next(hits.Length - 1)) % hits.Length;
            prev = pick;
            double gain = 0.72 + 0.28 * r.NextDouble();          // about -3 dB .. 0 dB
            if (b % 2 == 1) gain *= 0.9;                          // slight strong/weak feel
            int jitter = (int)((r.NextDouble() - 0.5) * jitterFrac * period);
            int at = ((b * period + jitter) % n + n) % n;
            double[] h = hits[pick];
            for (int i = 0; i < h.Length; i++) o[(at + i) % n] += h[i] * gain;
        }
        return o;
    }

    // Scales to an RMS target without exceeding a peak ceiling; returns 16-bit PCM bytes.
    public static byte[] Normalize(double[] s, double rmsTarget, double peakCeil)
    {
        double rms = Math.Max(1e-9, Rms(s)), peak = Math.Max(1e-9, Peak(s));
        double g = Math.Min(rmsTarget / rms, peakCeil / peak);
        byte[] o = new byte[s.Length * 2];
        for (int i = 0; i < s.Length; i++)
        {
            int v = (int)Math.Round(s[i] * g);
            if (v > 32767) v = 32767; else if (v < -32768) v = -32768;
            o[2 * i] = (byte)(v & 0xFF); o[2 * i + 1] = (byte)((v >> 8) & 0xFF);
        }
        return o;
    }

    // Like Normalize, but evens out loud spots with a soft limiter (tanh) so a sound with a few
    // loud peaks still reaches the RMS target.
    public static byte[] NormalizeSoft(double[] s, double rmsTarget, double peakCeil)
    {
        // Work on a copy whose peak sits at the ceiling, whatever scale the input has.
        double p0 = Math.Max(1e-9, Peak(s));
        double[] u = new double[s.Length];
        for (int i = 0; i < s.Length; i++) u[i] = s[i] * peakCeil / p0;
        s = u;
        double lo = 0.01, hi = 400;
        double[] t = new double[s.Length];
        for (int it = 0; it < 40; it++)
        {
            double g = Math.Sqrt(lo * hi);
            for (int i = 0; i < s.Length; i++) t[i] = peakCeil * Math.Tanh(g * s[i] / peakCeil);
            if (Rms(t) > rmsTarget) hi = g; else lo = g;
        }
        for (int i = 0; i < s.Length; i++) t[i] = peakCeil * Math.Tanh(lo * s[i] / peakCeil);
        return Normalize(t, Rms(t), peakCeil);
    }

    // G.711 mu-law (the mod's voice_pack::ulaw_decode is its inverse).
    public static byte[] ToUlaw(byte[] pcm)
    {
        int n = pcm.Length / 2;
        byte[] o = new byte[n];
        for (int i = 0; i < n; i++)
        {
            int x = BitConverter.ToInt16(pcm, i * 2);
            int sign = 0;
            if (x < 0) { sign = 0x80; x = -x; }
            if (x > 32635) x = 32635;
            x += 0x84;
            int exp = 7, mask = 0x4000;
            while ((x & mask) == 0 && exp > 0) { exp--; mask >>= 1; }
            int mant = (x >> (exp + 3)) & 0x0F;
            o[i] = (byte)(~(sign | (exp << 4) | mant) & 0xFF);
        }
        return o;
    }

    // Largest jump between neighbouring samples across the loop seam, relative to the largest
    // jump inside the loop (<= 1 means the seam is no rougher than the sound itself).
    public static double SeamRoughness(double[] s)
    {
        double inside = 1;
        for (int i = 1; i < s.Length; i++) inside = Math.Max(inside, Math.Abs(s[i] - s[i - 1]));
        return Math.Abs(s[0] - s[s.Length - 1]) / inside;
    }
}
