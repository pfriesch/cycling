ENTRY(entry)
MEMORY { iram (rx) : ORIGIN = 0x40378000, LENGTH = 0x4000  dram (rw) : ORIGIN = 0x3FCA0000, LENGTH = 0x18000 }
gpio_matrix_in = 0x40001a94;
gpio_matrix_out = 0x40001aa0;
crc32_le = 0x40001c98;
memcpy = 0x400011f4;
SECTIONS {
  .text : ALIGN(4) { *(.literal.entry .entry.literal .literal .literal.* .text.literal) *(.entry) *(.text .text.*) . = ALIGN(4); } > iram
  .data : ALIGN(16) { *(.rodata .rodata.* .data .data.*) . = ALIGN(4); } > dram
  .bss (NOLOAD) : ALIGN(16) { _bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); _bss_end = .; } > dram
}
