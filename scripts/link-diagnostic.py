"""Mesure Link IPv4 en lecture seule, sur les interfaces du poste Windows."""
import argparse
import select
import socket
import struct
import time

DISCOVERY = b"_asdp_v\x01"
LINK = b"_link_v\x01"
GROUP = "224.76.78.75"


def field(tag, value):
    return tag + struct.pack("!I", len(value)) + value


def fields(payload):
    result = {}
    while payload:
        tag, size = struct.unpack("!4sI", payload[:8])
        if len(payload) < 8 + size:
            raise ValueError("truncated field")
        result[tag] = payload[8:8 + size]
        payload = payload[8 + size:]
    return result


def measure(sock, target, session):
    sent = time.perf_counter_ns() // 1000
    sock.sendto(LINK + b"\x01" + field(b"__ht", struct.pack("!q", sent)), target)
    if not select.select([sock], [], [], 0.04)[0]:
        return None
    pong, sender = sock.recvfrom(512)
    received = time.perf_counter_ns() // 1000
    if sender != target or pong[:9] != LINK + b"\x02":
        return None
    parts = fields(pong[9:])
    if parts[b"sess"] != session or struct.unpack("!q", parts[b"__ht"])[0] != sent:
        return None
    ghost, = struct.unpack("!q", parts[b"__gt"])
    return received - sent, ghost - (received + sent) / 2


def run(seconds, discovery_port=20808):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as listener, socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("", discovery_port))
        addresses = {"127.0.0.1", "0.0.0.0"}
        addresses.update(row[4][0] for row in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET))
        joined = []
        for address in sorted(addresses):
            membership = socket.inet_aton(GROUP) + socket.inet_aton(address)
            try:
                listener.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, membership)
                joined.append(address)
            except OSError:
                pass
        if not joined:
            raise OSError("Aucune interface multicast accessible")
        print("Listening for Link on", ", ".join(joined), flush=True)
        deadline = time.monotonic() + seconds
        announcements = measurements = 0
        while time.monotonic() < deadline:
            if not select.select([listener], [], [], min(0.25, max(0, deadline-time.monotonic())))[0]:
                continue
            # Receive the full datagram so Windows cannot abort discovery with WSAEMSGSIZE.
            packet, sender = listener.recvfrom(65535)
            if not 20 <= len(packet) <= 512 or packet[:8] != DISCOVERY or packet[8] not in (1, 2):
                continue
            try:
                parts = fields(packet[20:])
                period, microbeats, origin = struct.unpack("!qqq", parts[b"tmln"])
                ip, port = struct.unpack("!4sH", parts[b"mep4"])
                if socket.inet_ntoa(ip) != sender[0] or not 10000 <= period <= 60000000:
                    continue
                announcements += 1
                sample = measure(probe, (sender[0], port), parts[b"sess"])
                if sample is None:
                    print(f"{sender[0]} | {60e6/period:.2f} BPM | phase en attente", flush=True)
                    continue
                rtt, offset = sample
                beat = microbeats / 1e6 + (time.perf_counter_ns() / 1000 + offset - origin) / period
                measurements += 1
                print(f"{sender[0]} | {60e6/period:.2f} BPM | temps {beat:.3f} | phase {beat % 1:.3f} | RTT {rtt/1000:.2f} ms", flush=True)
            except (KeyError, ValueError, struct.error, OSError):
                continue
        print(f"{announcements} announcements, {measurements} phase measurements in {seconds:g} s.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=float, default=20)
    args = parser.parse_args()
    run(args.seconds)
