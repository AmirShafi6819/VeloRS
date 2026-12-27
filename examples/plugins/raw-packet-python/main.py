"""Raw packet demo: observe Text packets, send a raw
LevelEvent. Copy sdk/python/velors.py next to this file
(or keep the sys.path fallback below, as hello-python does).
Example only -- verify on a real client before relying on it.
"""
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                "..", "..", "..", "sdk", "python"))
from velors import Plugin, command, on, packet_bytes  # noqa: E402


def level_event_packet(event_id, x, y, z, data=0):
    # LevelEvent (id 25), matching packets.rs
    # level_event_packet: zigzag Varint32 event, vec3f
    # position, zigzag Varint32 data.
    def varint(n):
        n = (n << 1) ^ (n >> 31)  # zigzag
        out = bytearray()
        while True:
            b = n & 0x7F
            n >>= 7
            out.append(b | (0x80 if n else 0))
            if not n:
                return bytes(out)
    return (bytes([25]) + varint(event_id)
            + struct.pack("<fff", x, y, z) + varint(data))


class RawPacketDemo(Plugin):
    @on("server.data_packet_receive")
    def on_packet(self, e):
        # Only ids in [packets] receive arrive here.
        raw = packet_bytes(e)
        print(f"raw packet id={e.data['packet_id']} "
              f"bytes={len(raw)} from {e.player.name}")
        # e.cancel() would drop the packet entirely.

    @command("rawdemo", description="Raw LevelEvent to self")
    def rawdemo(self, sender, args):
        pos = sender.position or {}
        sender.send_raw_packet(level_event_packet(
            2001, pos.get("x", 0), pos.get("y", 0),
            pos.get("z", 0)))
        return "raw LevelEvent sent"


if __name__ == "__main__":
    RawPacketDemo().run()
