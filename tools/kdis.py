#!/usr/bin/env python3
"""Tiny AArch64 kernel-module disassembler with relocation/rodata annotation."""
import sys
from collections import defaultdict
from elftools.elf.elffile import ELFFile
from capstone import Cs, CS_ARCH_ARM64, CS_MODE_LITTLE_ENDIAN


class Mod:
    def __init__(self, path):
        self.path = path
        self.f = open(path, 'rb')
        self.elf = ELFFile(self.f)
        self.symtab = self.elf.get_section_by_name('.symtab')
        self.syms = []
        self.sym_by_name = {}
        for s in self.symtab.iter_symbols():
            if s.name:
                self.syms.append(s)
                self.sym_by_name.setdefault(s.name, []).append(s)
        self.secs = [sec for sec in self.elf.iter_sections()]
        self.relocs = defaultdict(list)
        for sec in self.secs:
            if sec.name.startswith('.rela'):
                target = sec.name[len('.rela'):]
                for r in sec.iter_relocations():
                    sym = self.symtab.get_symbol(r['r_info_sym']) if r['r_info_sym'] else None
                    sname = sym.name if sym else ''
                    tsec = ''
                    if sym:
                        idx = sym['st_shndx']
                        if isinstance(idx, int) and idx < len(self.secs):
                            tsec = self.secs[idx].name
                    self.relocs[(target, r['r_offset'])].append((sname, tsec, r['r_info_type'], r['r_addend']))
        self.md = Cs(CS_ARCH_ARM64, CS_MODE_LITTLE_ENDIAN)
        self.md.detail = True

    def sec_for_func(self, s):
        idx = s['st_shndx']
        return self.secs[idx] if isinstance(idx, int) else self.elf.get_section(idx)

    def find_syms(self, pattern, exact=False):
        if exact:
            return [s for s in self.syms if s.name == pattern]
        return [s for s in self.syms if pattern.lower() in s.name.lower() and s['st_info']['type'] == 'STT_FUNC']

    def describe_reloc(self, name, tsec, typ, addend):
        txt = f"{name or '<' + tsec + '>'}+0x{addend:x}"
        if not name and tsec:
            sec = self.elf.get_section_by_name(tsec)
            if sec is not None:
                try:
                    data = sec.data()
                    off = addend
                    if 0 <= off < len(data):
                        z = data.find(b'\0', off, min(len(data), off + 160))
                        if z > off:
                            s = data[off:z]
                            t = bytes(b for b in s if b >= 32 or b in (9, 10, 13)).decode('ascii', 'replace')
                            if len(t) >= 2 and all(32 <= b < 127 or b in (1, 2, 3, 4, 5, 6, 7, 9, 10, 13) for b in s):
                                txt += f' "{t}"'
                        elif off + 8 <= len(data):
                            import struct
                            q = struct.unpack_from('<Q', data, off)[0]
                            txt += f' [={q:#x}]'
                except Exception:
                    pass
        return txt

    def disasm(self, sym, maxbytes=None, out=None):
        sec = self.sec_for_func(sym)
        off = sym['st_value']
        size = sym['st_size'] or 0
        if maxbytes:
            size = min(size, maxbytes)
        code = sec.data()[off:off + size]
        lines = [f"\n===== {sym.name} @ {sec.name}+0x{off:x} size={sym['st_size']} ====="]
        cur_page = {}
        for insn in self.md.disasm(code, off):
            ann = []
            rs = self.relocs.get((sec.name, insn.address), [])
            for (name, tsec, typ, addend) in rs:
                ann.append(self.describe_reloc(name, tsec, typ, addend))
            if insn.mnemonic == 'adrp':
                try:
                    cur_page[insn.operands[0].reg] = insn.operands[1].imm
                except Exception:
                    pass
            elif len(insn.operands) > 1:
                try:
                    mem = insn.operands[1].mem
                    if mem.base in cur_page and not ann:
                        ann.append(f"->0x{cur_page[mem.base] + mem.disp:x}")
                except Exception:
                    pass
            line = f"{insn.address:06x}: {insn.bytes.hex():<8} {insn.mnemonic:<8} {insn.op_str}"
            if ann:
                line += "   ; " + " | ".join(ann)
            lines.append(line)
        txt = '\n'.join(lines)
        if out:
            print(txt)
        return txt


if __name__ == '__main__':
    m = Mod(sys.argv[1])
    pat = sys.argv[2]
    exact = len(sys.argv) > 3 and sys.argv[3] == 'exact'
    found = m.find_syms(pat, exact)
    if not found:
        print('no function matching', pat)
        sys.exit(1)
    for s in found:
        m.disasm(s, out=True)
