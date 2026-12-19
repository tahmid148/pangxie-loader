#!/usr/bin/env python3
"""Patch skyline-dev/skyline beta (2eb226f, Apr 2026) subsdk9 so it skips its TCP logger setup.

Spelunky 2 1.28 uses a newer SDK where nn::socket::Initialize crashes when called from
Skyline's early init (null exp heap). This turns skyline_socket_init, start_listen_thread and
setup_socket_hooks into plain returns and writes an uncompressed NSO.

Usage: patch_skyline_sockets.py <subsdk9 in> <subsdk9 out>   (needs: pip install lz4)
"""
import struct,sys,lz4.block,hashlib
d=open(sys.argv[1],'rb').read(); out=sys.argv[2]
flags=struct.unpack_from('<I',d,0xC)[0]
segs=[]
for i in range(3):
  foff,moff,dsize=struct.unpack_from('<III',d,0x10+i*0x10)
  csize=struct.unpack_from('<I',d,0x60+i*4)[0]
  raw=d[foff:foff+csize]
  segs.append(bytearray(lz4.block.decompress(raw,uncompressed_size=dsize) if flags>>i&1 else raw))
RET=struct.pack('<I',0xd65f03c0)
expect={0x5164:0xf81e0ffe,0x51b4:0xa9bd4ffe,0x5254:0xf81e0ffe}  # str x30,[sp,#-0x20]! / stp x30,x19,[sp,#-0x30]!
for off,w in expect.items():
  cur=struct.unpack_from('<I',segs[0],off)[0]
  assert cur==w,(hex(off),hex(cur))
  segs[0][off:off+4]=RET
hdr=bytearray(d[:0x100])
struct.pack_into('<I',hdr,0xC,0)  # uncompressed, no hash check
pos=0x100; body=b''
for i,s in enumerate(segs):
  struct.pack_into('<I',hdr,0x10+i*0x10,pos)
  struct.pack_into('<I',hdr,0x60+i*4,len(s))
  hdr[0xA0+i*0x20:0xC0+i*0x20]=hashlib.sha256(s).digest()
  body+=bytes(s); pos+=len(s)
open(out,'wb').write(bytes(hdr)+body)
print('patched',len(hdr)+len(body))
