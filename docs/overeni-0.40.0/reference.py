"""Independent test vectors for the fixed 32-leaf tree (RFC 9162 §2.1)."""
from hashlib import sha256


def tree(items):
    if len(items) == 1:
        return sha256(b"\x00" + items[0]).digest()
    half = len(items) // 2
    return sha256(b"\x01" + tree(items[:half]) + tree(items[half:])).digest()


def path(items, index):
    if len(items) == 1:
        return b""
    half = len(items) // 2
    if index < half:
        return path(items[:half], index) + tree(items[half:])
    return path(items[half:], index - half) + tree(items[:half])


if __name__ == "__main__":
    leaves = [bytes([i]) * 32 for i in range(32)]
    proofs = [path(leaves, i) for i in range(32)]
    assert all(len(p) == 160 for p in proofs)
    print(tree(leaves).hex())
    print(sha256(b"".join(proofs)).hexdigest())
