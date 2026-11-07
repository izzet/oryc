"""Disposable Linux SSH/SFTP fixture. Loopback only; expires after 180 seconds.

Uses the remote machine's existing Paramiko. Only reads files in the supplied
experiment directory. Fixed password is test data, never a real account password.
"""
import os
from pathlib import Path
import socket
import sys
import threading
import time

import paramiko

root = Path(sys.argv[1]).resolve()
port = int(sys.argv[2])
mode = sys.argv[3] if len(sys.argv) > 3 else 'both'
host_key = paramiko.RSAKey.generate(2048)
(root / 'fixture_known_hosts').write_text(f'[127.0.0.1]:{port} {host_key.get_name()} {host_key.get_base64()}\n')


class Authentication(paramiko.ServerInterface):
    def check_auth_password(self, username, password):
        return paramiko.AUTH_SUCCESSFUL if mode in ('both', 'password') and username == 'fixture' and password == 'sshpdf-test-only' else paramiko.AUTH_FAILED

    def check_auth_publickey(self, username, key):
        allowed = {line.split()[1] for line in (root / 'fixture_agent.pub').read_text().splitlines() if line.strip()}
        return paramiko.AUTH_SUCCESSFUL if mode in ('both', 'publickey') and username == 'fixture' and key.get_base64() in allowed else paramiko.AUTH_FAILED

    def get_allowed_auths(self, username):
        return 'publickey,password' if mode == 'both' else mode

    def check_auth_interactive(self, username, submethods):
        if mode != 'keyboard-interactive' or username != 'fixture':
            return paramiko.AUTH_FAILED
        return paramiko.InteractiveQuery('Fixture verification', 'Disposable test challenge', ('Verification code', False))

    def check_auth_interactive_response(self, responses):
        return paramiko.AUTH_SUCCESSFUL if responses == ['sshpdf-test-only'] else paramiko.AUTH_FAILED

    def check_channel_request(self, kind, chanid):
        return paramiko.OPEN_SUCCEEDED if kind == 'session' else paramiko.OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED


class ReadOnlySftp(paramiko.SFTPServerInterface):
    def local(self, path):
        candidate = (root / path.lstrip('/')).resolve()
        if candidate != root and root not in candidate.parents:
            raise PermissionError('Outside fixture root')
        return candidate

    def stat(self, path):
        try:
            return paramiko.SFTPAttributes.from_stat(self.local(path).stat())
        except OSError as error:
            return paramiko.SFTPServer.convert_errno(error.errno or 13)

    lstat = stat

    def list_folder(self, path):
        try:
            entries = []
            for file in self.local(path).iterdir():
                attr = paramiko.SFTPAttributes.from_stat(file.stat())
                attr.filename = file.name
                entries.append(attr)
            return entries
        except OSError as error:
            return paramiko.SFTPServer.convert_errno(error.errno or 13)

    def open(self, path, flags, attr):
        if flags & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_TRUNC | os.O_APPEND):
            return paramiko.SFTP_PERMISSION_DENIED
        try:
            handle = paramiko.SFTPHandle(flags)
            handle.readfile = self.local(path).open('rb')
            return handle
        except OSError as error:
            return paramiko.SFTPServer.convert_errno(error.errno or 13)


def serve(connection):
    transport = paramiko.Transport(connection)
    try:
        transport.add_server_key(host_key)
        transport.set_subsystem_handler('sftp', paramiko.SFTPServer, ReadOnlySftp)
        transport.start_server(server=Authentication())
        while transport.is_active():
            time.sleep(.1)
    finally:
        transport.close()


listener = socket.socket()
listener.bind(('127.0.0.1', port))
listener.listen(5)
listener.settimeout(1)
print('READY loopback-only disposable SSH/SFTP fixture', flush=True)
deadline = time.monotonic() + 180
while time.monotonic() < deadline:
    try:
        connection, _ = listener.accept()
        threading.Thread(target=serve, args=(connection,), daemon=True).start()
    except socket.timeout:
        pass
listener.close()
