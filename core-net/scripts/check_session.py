"""Start two independent local endpoints; print only diagnostic results."""
import pathlib
import queue
import secrets
import subprocess
import sys
import threading
import uuid

root = pathlib.Path(__file__).resolve().parents[2]
helper = root / "core-net" / "target" / "release" / "session.exe"
if not helper.is_file():
    helper = root / "core-net" / "target" / "debug" / "session.exe"
identity_dir = root / ".toolchains" / "session-check" / uuid.uuid4().hex
identity_dir.mkdir(parents=True)
code = secrets.token_hex(8) + "\n"

def read_lines(stream, destination):
    for line in iter(stream.readline, ""):
        destination.put(line.rstrip())

watch = "watch" in sys.argv
video = "video" in sys.argv
file_test = "file" in sys.argv
long_test = "long" in sys.argv
accept_files = file_test and "disabled" not in sys.argv
host_mode = "control" if watch else "host" if video or accept_files else "listen"
receive = identity_dir / "receive"
receive.mkdir()
host_args = [str(helper), host_mode, str(identity_dir / "server.bin")]
if accept_files:
    host_args.append(str(receive))
long_code = secrets.token_hex(9) + "\n"
credential = identity_dir / "long-code.bin"
if long_test:
    subprocess.run([str(helper), "set-long", host_args[2]], input=long_code, check=True,
                   text=True, encoding="utf-8", timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    assert credential.is_file() and long_code.strip().encode() not in credential.read_bytes()
def start_host():
    return subprocess.Popen(host_args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW)


def wait_ticket(host):
    lines = queue.Queue()
    threading.Thread(target=read_lines, args=(host.stdout, lines), daemon=True).start()
    host.stdin.write(code)
    host.stdin.close()
    for _ in range(10):
        line = lines.get(timeout=20)
        if line.startswith("Ticket: "):
            return line[8:]
    raise RuntimeError("server did not supply a ticket")


def clear_credential():
    subprocess.run([str(helper), "clear-long", host_args[2]], check=True,
                   timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    assert not credential.exists()


host = start_host()
try:
    ticket = wait_ticket(host)
    args = [str(helper), "watch" if watch else "view" if video else "send" if file_test else "ping", str(identity_dir / "client.bin"), ticket]
    if long_test:
        def ping(test_code, long_mode):
            command = args.copy()
            command[1] = "ping-long" if long_mode else "ping"
            return subprocess.run(command, input=test_code, capture_output=True, text=True, encoding="utf-8",
                                  timeout=45, creationflags=subprocess.CREATE_NO_WINDOW)

        assert ping(code, False).returncode == 0
        result = ping(long_code, True)
        assert result.returncode == 0, result.stderr
        assert ping("WrongCode123\n", True).returncode != 0
        assert ping(long_code, False).returncode != 0
        host.terminate()
        host.wait(timeout=10)
        clear_credential()
        host = start_host()
        args[3] = wait_ticket(host)
        assert ping(long_code, True).returncode != 0
        assert ping(code, False).returncode == 0
        print("Temporary and long codes verified; wrong code, wrong mode and revoked long code rejected.")
    elif file_test:
        sample = identity_dir / "测试样本.bin"
        content = secrets.token_bytes(150_000)
        sample.write_bytes(content)
        args.append(str(sample))

        def send_file(secret):
            return subprocess.run(args, input=secret, capture_output=True, text=True, encoding="utf-8",
                                  timeout=45, creationflags=subprocess.CREATE_NO_WINDOW)

        target = receive / sample.name
        if accept_files:
            assert send_file("WrongCode87\n").returncode != 0 and not target.exists()
            received = send_file(code)
            assert received.returncode == 0, received.stderr
            assert target.read_bytes() == content
            sample.write_bytes(b"replacement")
            assert send_file(code).returncode != 0 and target.read_bytes() == content
            assert list(receive.iterdir()) == [target]
            print("File bytes verified; wrong code and duplicate destination rejected.")
        else:
            assert send_file(code).returncode != 0 and not target.exists()
            print("File receive denied when not enabled on host.")
    elif watch:
        client_lines = queue.Queue()
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf-8", creationflags=subprocess.CREATE_NO_WINDOW) as client:
            try:
                threading.Thread(target=read_lines, args=(client.stdout, client_lines), daemon=True).start()
                client.stdin.write(code)
                client.stdin.close()
                line = client_lines.get(timeout=30)
                if not line.startswith("Remote session ready: "):
                    raise RuntimeError(line.strip() or "viewer did not report readiness")
                print("Authenticated native viewer opened in view-only mode.")
            finally:
                client.terminate()
    else:
        client = subprocess.run(args, input=code, capture_output=True, text=True, encoding="utf-8",
                                timeout=45, creationflags=subprocess.CREATE_NO_WINDOW)
        if client.returncode:
            raise RuntimeError(client.stderr.strip() or "client failed")
        print(client.stdout.strip())
finally:
    host.terminate()
    host.wait(timeout=10)
    if long_test:
        clear_credential()
