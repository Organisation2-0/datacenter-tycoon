#!/usr/bin/env python3
"""Nimmt rohe Bilder vom Spiel (stdin) entgegen und macht daraus ein MP4 mit Ton.

Wird vom Spiel im Modus ``DCT_TRAILER=render`` gestartet (siehe ``tools\\trailer_render.ps1``):

* stdin: 8 Byte Kopf (Breite, Höhe als u32 little endian), danach beliebig viele Bilder als
  rohes RGB24 (Breite x Höhe x 3 Byte).
* Je ``--substeps`` Bilder ergeben ein Videobild; gemittelt werden die letzten ``--blend`` davon
  (Bewegungsunschärfe wie bei einer Kamera und weniger Raytracing-Rauschen).
* Ton: ``--audio`` wird auf die Videolänge gekürzt und am Ende ausgeblendet.

Benötigt: pip install av numpy
"""
import argparse
import os
import struct
import sys
import warnings
from fractions import Fraction

import av
import numpy as np

warnings.filterwarnings("ignore")  # PyAV meldet veraltete Attribute, die hier keine Rolle spielen


def read_exact(stream, buffer):
    """Füllt ``buffer`` vollständig; False bei Ende der Daten."""
    view = memoryview(buffer)
    got = 0
    while got < len(view):
        n = stream.readinto(view[got:])
        if not n:
            return False
        got += n
    return True


# Encoder: (Name, Optionen, Pixelformat). Intel QuickSync (z. B. Arc B580) ist schnell und sehr gut;
# x264 auf der CPU ist die langsamere Rückfallebene.
ENCODERS = {
    "av1_qsv": ({"preset": "veryslow", "global_quality": "18"}, "nv12"),
    "h264_qsv": ({"preset": "veryslow", "global_quality": "17"}, "nv12"),
    "libx264": ({"crf": "14", "preset": "slow"}, "yuv420p"),
}
ORDER = {
    "auto": ["av1_qsv", "h264_qsv", "libx264"],
    "av1": ["av1_qsv", "libx264"],
    "h264": ["h264_qsv", "libx264"],
    "cpu": ["libx264"],
}


def open_video_encoder(path, name, width, height, fps):
    options, pix_fmt = ENCODERS[name]
    container = av.open(path, "w")
    stream = container.add_stream(name, rate=Fraction(fps), options=options)
    stream.width, stream.height, stream.pix_fmt = width, height, pix_fmt
    ctx = stream.codec_context
    ctx.colorspace, ctx.color_primaries, ctx.color_trc, ctx.color_range = 1, 1, 1, 1  # BT.709, TV
    ctx.open()
    return container, stream, pix_fmt


def encode_video(args, path):
    """Liest die Bilder, kodiert sie und gibt (Container, Videostream, Pakete, Bildanzahl) zurück.

    Die Pakete bleiben im Speicher (einige 100 MB) und werden erst am Ende zusammen mit dem Ton
    geschrieben – so muss die fertige Datei nie wieder dekodiert oder erneut gelesen werden
    (für AV1 gibt es in dieser Python-Version keinen Software-Decoder).
    """
    header = sys.stdin.buffer.read(8)
    if len(header) < 8:
        raise SystemExit("Keine Bilder empfangen.")
    width, height = struct.unpack("<II", header)
    print(f"Bildgröße {width}x{height}, {args.fps} fps, {args.substeps} Teilbilder je Bild, Mittelung über {args.blend}", flush=True)
    container = stream = None
    pix_fmt = "yuv420p"
    for name in ORDER[args.codec]:
        try:
            container, stream, pix_fmt = open_video_encoder(path, name, width, height, args.fps)
            print(f"Video-Encoder: {name}", flush=True)
            break
        except Exception as error:  # noqa: BLE001 – nächsten Encoder versuchen
            print(f"{name} nicht nutzbar ({error}); versuche den nächsten …", flush=True)
    if stream is None:
        raise SystemExit("Kein Video-Encoder verfügbar.")

    packets = []

    def keep(batch):
        for packet in batch:
            if packet.size:
                packets.append(packet)

    frame_bytes = width * height * 3
    buffer = np.empty(frame_bytes, dtype=np.uint8)
    acc = np.zeros(frame_bytes, dtype=np.uint32)
    count = 0
    index = 0
    out_frames = 0
    keep_from = args.substeps - args.blend
    while read_exact(sys.stdin.buffer, buffer):
        if index >= keep_from:
            acc += buffer
            count += 1
        index += 1
        if index == args.substeps:
            rgb = (acc // max(count, 1)).astype(np.uint8).reshape(height, width, 3)
            frame = av.VideoFrame.from_ndarray(rgb, format="rgb24")
            frame = frame.reformat(format=pix_fmt, dst_colorspace=av.video.reformatter.Colorspace.ITU709)
            frame.pts = out_frames
            keep(stream.encode(frame))
            out_frames += 1
            acc[:] = 0
            count = 0
            index = 0
            if out_frames % 60 == 0:
                print(f"  {out_frames} Bilder ({out_frames / args.fps:.1f} s)", flush=True)
    keep(stream.encode())
    return container, stream, packets, out_frames


def load_audio(audio_path, seconds, fade_s, rate=48000):
    """Song als Stereo-Samples (float), auf ``seconds`` gekürzt und am Ende ausgeblendet."""
    aud = av.open(audio_path)
    resampler = av.AudioResampler(format="fltp", layout="stereo", rate=rate)
    chunks = []
    for frame in aud.decode(aud.streams.audio[0]):
        for f in resampler.resample(frame):
            chunks.append(f.to_ndarray())
    for f in resampler.resample(None):
        chunks.append(f.to_ndarray())
    samples = np.concatenate(chunks, axis=1)[:, : int(seconds * rate)]
    ramp = min(int(fade_s * rate), samples.shape[1])
    if ramp > 0:
        samples[:, -ramp:] *= np.linspace(1.0, 0.0, ramp, dtype=np.float32)
    return samples


def write_file(container, video_stream, video_packets, audio_path, seconds, fade_s):
    """Video und (falls vorhanden) Ton nach Zeit sortiert in die Datei schreiben."""
    items = [(float(p.dts * p.time_base), 0, p) for p in video_packets if p.dts is not None]
    audio_stream = None
    if audio_path:
        rate = 48000
        samples = load_audio(audio_path, seconds, fade_s, rate)
        audio_stream = container.add_stream("aac", rate=rate, layout="stereo")
        audio_stream.codec_context.bit_rate = 256_000
        pts = 0
        for start in range(0, samples.shape[1], 1024):
            block = np.ascontiguousarray(samples[:, start : start + 1024])
            frame = av.AudioFrame.from_ndarray(block, format="fltp", layout="stereo")
            frame.sample_rate = rate
            frame.pts = pts
            pts += block.shape[1]
            for p in audio_stream.encode(frame):
                items.append((float(p.dts * p.time_base), 1, p))
        for p in audio_stream.encode():
            items.append((float(p.dts * p.time_base), 1, p))
    for _, kind, packet in sorted(items, key=lambda item: (item[0], item[1])):
        packet.stream = video_stream if kind == 0 else audio_stream
        container.mux(packet)
    container.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out")
    parser.add_argument("--audio", default="")
    parser.add_argument("--fps", type=int, default=60)
    parser.add_argument("--substeps", type=int, default=4)
    parser.add_argument("--blend", type=int, default=4)
    parser.add_argument(
        "--codec",
        choices=list(ORDER),
        default=os.environ.get("DCT_TRAILER_CODEC", "auto"),
        help="auto = AV1 per QuickSync, sonst H.264 per QuickSync, sonst x264 auf der CPU",
    )
    parser.add_argument("--fade", type=float, default=1.5, help="Ton-Ausblendung am Ende in Sekunden")
    args = parser.parse_args()
    args.blend = max(1, min(args.blend, args.substeps))

    container, stream, packets, frames = encode_video(args, args.out)
    seconds = frames / args.fps
    print(f"Video fertig: {frames} Bilder = {seconds:.1f} s. Schreibe die Datei mit Ton …", flush=True)
    write_file(container, stream, packets, args.audio or None, seconds, args.fade)
    print(f"Fertig: {args.out}", flush=True)


if __name__ == "__main__":
    main()
