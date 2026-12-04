# Read-only Dygma Focus query: python3 -I focus.py <port> <command...>
import os, sys, termios, time, select
port, cmds = sys.argv[1], sys.argv[2:]
fd = os.open(port, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
attrs = termios.tcgetattr(fd)
attrs[0] = 0; attrs[1] = 0; attrs[3] = 0                      # raw: iflag, oflag, lflag
attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
attrs[4] = attrs[5] = termios.B115200
termios.tcsetattr(fd, termios.TCSANOW, attrs)
def ask(cmd):
    os.write(fd, (cmd + "\n").encode())
    buf, deadline = b"", time.time() + 3
    while time.time() < deadline:
        r, _, _ = select.select([fd], [], [], 0.2)
        if r:
            try: buf += os.read(fd, 4096)
            except BlockingIOError: pass
            if buf.rstrip().endswith(b"\r\n.") or buf.rstrip().endswith(b"\n.") or buf.strip() == b".": break
    return buf.decode(errors="replace").replace("\r", "").rstrip()
for c in cmds:
    print(f"### {c}\n{ask(c)}")
os.close(fd)
