#!/usr/bin/env python3
"""Build a Skyline-compatible main.npdm for Spelunky 2 from the game's own main.npdm.

Keeps the game's memory flags, system resource size and thread settings, adds the syscalls
Skyline needs (taken from Skyline's cross.npdm) and grants full filesystem access so the
loader can read sd:/spelunky2/mods.

Usage: patch_npdm.py <game main.npdm> <skyline cross.npdm> <output main.npdm>
"""
import struct,sys
game=open(sys.argv[1],'rb').read(); sky=open(sys.argv[2],'rb').read(); out=sys.argv[3]
def parse(d):
  aci_off,aci_sz,acid_off,acid_sz=struct.unpack_from('<IIII',d,0x70)
  return aci_off,aci_sz,acid_off,acid_sz
def kac_words(d,sec,base):
  ko,ks=struct.unpack_from('<II',d,sec+base+0x10)
  return list(struct.unpack_from('<%dI'%(ks//4),d,sec+ko))
def svcset(words):
  s=set()
  for v in words:
    if v&0x1f==0xf:
      idx=(v>>29)&7; m=(v>>5)&0xffffff
      s|={idx*24+b for b in range(24) if m>>b&1}
  return s
def svcwords(s):
  ws=[]
  for idx in range(8):
    m=0
    for b in range(24):
      if idx*24+b in s: m|=1<<b
    if m: ws.append((idx<<29)|(m<<5)|0xf)
  return ws
def newkac(words,svcs):
  thread=[w for w in words if w&0xf==0x7]
  other=[w for w in words if w&0xf!=0x7 and w&0x1f!=0xf]
  return thread+svcwords(svcs)+other
ga=parse(game); sa=parse(sky)
skysvc=svcset(kac_words(sky,sa[0],0x20))
def rebuild_section(d,off,size,base,svcs):
  sec=bytearray(d[off:off+size])
  ko,ks=struct.unpack_from('<II',sec,base+0x10)
  assert ko+ks==size, (hex(ko),hex(ks),hex(size))
  words=newkac(list(struct.unpack_from('<%dI'%(ks//4),sec,ko)),svcs)
  fo,_=struct.unpack_from('<II',sec,base)
  struct.pack_into('<Q',sec,fo+4,0xFFFFFFFFFFFFFFFF)  # FS permissions: all (SD card for Skyline)
  kac=struct.pack('<%dI'%len(words),*words)
  sec=sec[:ko]+kac
  struct.pack_into('<I',sec,base+0x14,len(kac))
  return bytes(sec)
gsvc=svcset(kac_words(game,ga[0],0x20))
allsvc=gsvc|skysvc
acid=bytearray(rebuild_section(game,ga[2],ga[3],0x220,allsvc))
struct.pack_into('<I',acid,0x204,len(acid)-0x100)
aci=rebuild_section(game,ga[0],ga[1],0x20,allsvc)
hdr=bytearray(game[:0x80])
acid_off=0x80; aci_off=(acid_off+len(acid)+0xf)&~0xf
struct.pack_into('<IIII',hdr,0x70,aci_off,len(aci),acid_off,len(acid))
res=bytearray(hdr)+acid; res+=b'\0'*(aci_off-len(res)); res+=aci
open(out,'wb').write(res)
print('added svcs',sorted(hex(x) for x in allsvc-gsvc))
