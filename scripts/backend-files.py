"""Portable locking and atomic local backend file operations."""
import fcntl
import os
from pathlib import Path
import secrets
import stat
import sys
import tempfile
import uuid

LIMIT = 1024 * 1024


def private_directory(path):
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = path.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid():
        raise ValueError('runtime must be an owned directory')


def read(path, private=False):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, 'rb') as file:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or (private and
            (info.st_uid != os.getuid() or info.st_mode & 0o077)):
            raise ValueError('invalid runtime file ownership or mode')
        data = file.read(LIMIT + 1)
    if len(data) > LIMIT:
        raise ValueError('runtime file exceeds 1 MiB')
    return data


def publish(path, data, mode, replace=False):
    fd, temporary = tempfile.mkstemp(prefix='.bootstrap-', dir=path.parent)
    try:
        with os.fdopen(fd, 'wb') as file:
            os.fchmod(fd, mode)
            file.write(data)
            file.flush()
            os.fsync(fd)
        if replace:
            os.replace(temporary, path)
        else:
            os.link(temporary, path, follow_symlinks=False)
    finally:
        Path(temporary).unlink(missing_ok=True)


def main(action, *args):
    if action == 'lock':
        directory, mode, script, *command = args
        directory = Path(directory)
        private_directory(directory)
        fd = os.open(directory / 'lifecycle.lock',
                     os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid():
            raise ValueError('invalid lifecycle lock')
        fcntl.flock(fd, (fcntl.LOCK_SH if mode == 'shared' else fcntl.LOCK_EX) | fcntl.LOCK_NB)
        os.set_inheritable(fd, True)
        os.environ['SCREENROOM_INTERNAL_LOCK_FD'] = str(fd)
        os.execvp('bash', ['bash', script, '--locked', *command])
    if action == 'verify-lock':
        directory, mode = args
        fd = int(os.environ.get('SCREENROOM_INTERNAL_LOCK_FD', '-1'))
        current = os.fstat(fd)
        named = (Path(directory) / 'lifecycle.lock').lstat()
        if not os.path.samestat(current, named):
            raise ValueError('invalid lifecycle lock')
        fcntl.flock(fd, (fcntl.LOCK_SH if mode == 'shared' else fcntl.LOCK_EX) | fcntl.LOCK_NB)
        return
    if action == 'uuid':
        print(uuid.uuid4() if not args else uuid.UUID(args[0]))
        return
    path = Path(args[0])
    if action in ('read', 'read-private'):
        sys.stdout.buffer.write(read(path, action == 'read-private'))
    elif action in ('create', 'replace'):
        content = sys.stdin.buffer.read(LIMIT + 1)
        if len(content) > LIMIT:
            raise ValueError('runtime input exceeds 1 MiB')
        publish(path, content, int(args[1], 8), replace=action == 'replace')
    elif action == 'create-env':
        content = [f'GARAGE_RPC_SECRET={secrets.token_hex(32)}']
        for role in ('CATALOG', 'WORKER'):
            content.extend([f'{role}_S3_KEY=GK{secrets.token_hex(12)}',
                            f'{role}_S3_SECRET={secrets.token_hex(32)}'])
        publish(path, ('\n'.join(content) + '\n').encode(), 0o600)
    else:
        raise ValueError('unknown file operation')


if __name__ == '__main__':
    try:
        main(*sys.argv[1:])
    except BlockingIOError:
        sys.exit('backend: lifecycle lock is busy')
    except (ValueError, TypeError, AttributeError, OSError, RecursionError):
        sys.exit('backend: invalid or unavailable runtime file')
