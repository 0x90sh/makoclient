#!/usr/bin/env python3
"""A TCP proxy that delays both directions and writes every packet frame down.

  proxy.py --out DIR --server 127.0.0.1:25571 26040:40:10 26120:120:30

Each PORT:RTT:JITTER listens on PORT. One way takes RTT/2, plus or minus up to JITTER/2 (evenly spread); packets stay
in order, so a late one holds up the ones behind it, as on a real line. For every connection DIR gets one file:
records of (direction, nanoseconds in, nanoseconds out, length, stored length, first bytes of the frame).
"""
import argparse
import asyncio
import random
import struct
import time

KEEP = 4096


def split(buffer):
    """Takes whole frames (length prefix cut off) from the front of `buffer`."""
    while True:
        length = shift = at = 0
        while True:
            if at >= len(buffer) or at >= 5:
                return
            byte = buffer[at]
            at += 1
            length |= (byte & 0x7F) << shift
            shift += 7
            if not byte & 0x80:
                break
        if len(buffer) < at + length:
            return
        yield bytes(buffer[at:at + length])
        del buffer[:at + length]


async def pump(reader, writer, way, half, jitter, log, dice):
    queue = asyncio.Queue()
    buffer = bytearray()

    async def send():
        while True:
            item = await queue.get()
            if item is None:
                break
            due, data = item
            wait = due - time.monotonic()
            if wait > 0:
                await asyncio.sleep(wait)
            writer.write(data)
            await writer.drain()
        writer.close()

    sender = asyncio.create_task(send())
    last = 0.0
    try:
        while data := await reader.read(65536):
            now = time.monotonic()
            due = max(last, now + max(0.0, half + dice.uniform(-jitter, jitter)))
            last = due
            queue.put_nowait((due, data))
            buffer += data
            for frame in split(buffer):
                log.write(struct.pack('<BqqII', way, int(now * 1e9), int(due * 1e9), len(frame), min(len(frame), KEEP)))
                log.write(frame[:KEEP])
    except (ConnectionError, OSError):
        pass
    queue.put_nowait(None)
    try:
        await sender
    except (ConnectionError, OSError):
        pass


async def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--out', required=True)
    parser.add_argument('--server', default='127.0.0.1:25571')
    parser.add_argument('ports', nargs='+')
    args = parser.parse_args()
    host, port = args.server.rsplit(':', 1)
    count = 0

    def handler(listen, rtt, jitter):
        async def handle(reader, writer):
            nonlocal count
            count += 1
            number = count
            try:
                up_reader, up_writer = await asyncio.open_connection(host, int(port))
            except OSError:
                writer.close()
                return
            dice = random.Random(number)
            with open(f'{args.out}/cap-{number:03}-{listen}.bin', 'wb') as log:
                half, spread = rtt / 2000, jitter / 2000
                await asyncio.gather(pump(reader, up_writer, 0, half, spread, log, dice),
                                     pump(up_reader, writer, 1, half, spread, log, dice))
        return handle

    servers = []
    for spec in args.ports:
        listen, rtt, jitter = (int(part) for part in spec.split(':'))
        servers.append(await asyncio.start_server(handler(listen, rtt, jitter), '127.0.0.1', listen))
        print(f'port {listen}: {rtt} ms there and back, +- {jitter}', flush=True)
    await asyncio.gather(*(server.serve_forever() for server in servers))


asyncio.run(main())
