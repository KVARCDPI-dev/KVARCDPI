param(
    [string]$AssetsDir = (Join-Path $PSScriptRoot '..\crates\app\assets')
)

$ErrorActionPreference = 'Stop'
$AssetsDir = [System.IO.Path]::GetFullPath($AssetsDir)
$logoPath = Join-Path $AssetsDir 'kvarcdpi_logo_source.png'
$crystalPath = Join-Path $AssetsDir 'kvarcdpi_crystal.png'
if (-not (Test-Path -LiteralPath $logoPath)) { throw "Logo source not found: $logoPath" }
if (-not (Test-Path -LiteralPath $crystalPath)) { throw "Crystal cutout not found: $crystalPath" }
Add-Type -AssemblyName System.Drawing

$sourceCode = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;

public static class KvarcDpiAssetBuilder
{
    private static int RowOffset(int y, int height, int stride)
    {
        int absStride = Math.Abs(stride);
        return stride >= 0 ? y * absStride : (height - 1 - y) * absStride;
    }

    private static void AddIfBackground(byte[] bytes, bool[] seen, Queue<int> queue,
        int width, int height, int stride, int x, int y)
    {
        int index = y * width + x;
        if (seen[index]) return;
        int offset = RowOffset(y, height, stride) + x * 4;
        byte b = bytes[offset], g = bytes[offset + 1], r = bytes[offset + 2];
        if (r <= 22 && g <= 22 && b <= 22)
        {
            seen[index] = true;
            queue.Enqueue(index);
        }
    }

    private static Bitmap RemoveOuterBlack(Bitmap input)
    {
        Bitmap work = new Bitmap(input.Width, input.Height, PixelFormat.Format32bppArgb);
        using (Graphics g = Graphics.FromImage(work))
        {
            g.Clear(Color.Transparent);
            g.DrawImage(input, 0, 0, input.Width, input.Height);
        }
        Rectangle rect = new Rectangle(0, 0, work.Width, work.Height);
        BitmapData data = work.LockBits(rect, ImageLockMode.ReadWrite, PixelFormat.Format32bppArgb);
        try
        {
            int stride = data.Stride;
            int absStride = Math.Abs(stride);
            byte[] bytes = new byte[absStride * work.Height];
            Marshal.Copy(data.Scan0, bytes, 0, bytes.Length);
            bool[] seen = new bool[work.Width * work.Height];
            Queue<int> queue = new Queue<int>();
            for (int x = 0; x < work.Width; x++)
            {
                AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x, 0);
                AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x, work.Height - 1);
            }
            for (int y = 0; y < work.Height; y++)
            {
                AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, 0, y);
                AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, work.Width - 1, y);
            }
            while (queue.Count > 0)
            {
                int index = queue.Dequeue();
                int x = index % work.Width, y = index / work.Width;
                int offset = RowOffset(y, work.Height, stride) + x * 4;
                bytes[offset] = bytes[offset + 1] = bytes[offset + 2] = bytes[offset + 3] = 0;
                if (x > 0) AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x - 1, y);
                if (x + 1 < work.Width) AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x + 1, y);
                if (y > 0) AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x, y - 1);
                if (y + 1 < work.Height) AddIfBackground(bytes, seen, queue, work.Width, work.Height, stride, x, y + 1);
            }
            Marshal.Copy(bytes, 0, data.Scan0, bytes.Length);
        }
        finally { work.UnlockBits(data); }
        return work;
    }

    private static Bitmap ResizeSquare(Bitmap input, int size)
    {
        Bitmap output = new Bitmap(size, size, PixelFormat.Format32bppArgb);
        using (Graphics g = Graphics.FromImage(output))
        {
            g.Clear(Color.Transparent);
            g.CompositingMode = CompositingMode.SourceOver;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.SmoothingMode = SmoothingMode.HighQuality;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.DrawImage(input, new Rectangle(0, 0, size, size), 0, 0, input.Width, input.Height, GraphicsUnit.Pixel);
        }
        return output;
    }

    private static void SaveRgba(Bitmap bitmap, string path)
    {
        Rectangle rect = new Rectangle(0, 0, bitmap.Width, bitmap.Height);
        BitmapData data = bitmap.LockBits(rect, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
        try
        {
            int stride = data.Stride, absStride = Math.Abs(stride);
            byte[] bgra = new byte[absStride * bitmap.Height];
            Marshal.Copy(data.Scan0, bgra, 0, bgra.Length);
            byte[] rgba = new byte[bitmap.Width * bitmap.Height * 4];
            for (int y = 0; y < bitmap.Height; y++)
            {
                int sourceRow = RowOffset(y, bitmap.Height, stride);
                for (int x = 0; x < bitmap.Width; x++)
                {
                    int s = sourceRow + x * 4, t = (y * bitmap.Width + x) * 4;
                    rgba[t] = bgra[s + 2]; rgba[t + 1] = bgra[s + 1];
                    rgba[t + 2] = bgra[s]; rgba[t + 3] = bgra[s + 3];
                }
            }
            File.WriteAllBytes(path, rgba);
        }
        finally { bitmap.UnlockBits(data); }
    }

    private static byte[] PngFrame(Bitmap source, int size)
    {
        using (Bitmap frame = ResizeSquare(source, size))
        using (MemoryStream memory = new MemoryStream())
        {
            frame.Save(memory, ImageFormat.Png);
            return memory.ToArray();
        }
    }

    private static void SaveIco(Bitmap bitmap, string path)
    {
        int[] sizes = new int[] { 256, 128, 64, 48, 32, 16 };
        List<byte[]> frames = new List<byte[]>();
        foreach (int size in sizes) frames.Add(PngFrame(bitmap, size));
        using (FileStream stream = File.Create(path))
        using (BinaryWriter writer = new BinaryWriter(stream))
        {
            writer.Write((ushort)0); writer.Write((ushort)1); writer.Write((ushort)sizes.Length);
            int offset = 6 + 16 * sizes.Length;
            for (int i = 0; i < sizes.Length; i++)
            {
                byte dimension = sizes[i] == 256 ? (byte)0 : (byte)sizes[i];
                writer.Write(dimension); writer.Write(dimension); writer.Write((byte)0); writer.Write((byte)0);
                writer.Write((ushort)1); writer.Write((ushort)32);
                writer.Write((uint)frames[i].Length); writer.Write((uint)offset);
                offset += frames[i].Length;
            }
            foreach (byte[] frame in frames) writer.Write(frame);
        }
    }

    public static void Prepare(string assetsDir, string logoPath, string crystalPath)
    {
        using (Bitmap source = new Bitmap(logoPath))
        using (Bitmap keyed = RemoveOuterBlack(source))
        using (Bitmap icon = ResizeSquare(keyed, 256))
        {
            icon.Save(Path.Combine(assetsDir, "KVARCDPI_icon.png"), ImageFormat.Png);
            SaveRgba(icon, Path.Combine(assetsDir, "kvarcdpi_logo_256.rgba"));
            SaveIco(icon, Path.Combine(assetsDir, "KVARCDPI.ico"));
        }
        using (Bitmap crystalSource = new Bitmap(crystalPath))
        using (Bitmap crystal = ResizeSquare(crystalSource, 512))
        {
            SaveRgba(crystal, Path.Combine(assetsDir, "kvarcdpi_crystal_512.rgba"));
            crystal.Save(Path.Combine(assetsDir, "kvarcdpi_crystal_512.png"), ImageFormat.Png);
        }
    }
}
'@

Add-Type -TypeDefinition $sourceCode -ReferencedAssemblies 'System.Drawing.dll'
[KvarcDpiAssetBuilder]::Prepare($AssetsDir, $logoPath, $crystalPath)
Get-ChildItem -LiteralPath $AssetsDir -File | Where-Object { $_.Name -match 'KVARCDPI_icon|KVARCDPI\.ico|_256\.rgba|_512\.(rgba|png)$' } | Select-Object Name, Length
