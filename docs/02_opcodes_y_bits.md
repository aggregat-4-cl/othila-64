# Hölle-ISA v1.0 — Formato de instrucción, opcodes y codificación de bits

**Depende de:** `01_arquitectura.md`.
**Norma:** toda instrucción Hölle-ISA v1.0 ocupa exactamente **64 bits** y se
almacena en SRAM en **little-endian** (los 8 bytes de la instrucción se
interpretan como un entero de 64 bits cuyo bit 0 es el LSB del primer byte).

---

## 1. Formato fijo de 64 bits

```text
 63      58 57   54 53   50 49 47 46      41 40      35 34      29 28             0
+----------+-------+-------+------+----------+----------+----------+---------------+
| OPCODE   | DTYPE | ACT   | NORM | DST      | SRC1     | SRC2     | IMM_OFFSET    |
|  6 bits  | 4 b   | 4 b   | 3 b  | 6 bits   | 6 bits   | 6 bits   | 29 bits       |
+----------+-------+-------+------+----------+----------+----------+---------------+
```

| Campo | Bits | Ancho | Posición del LSB | Función general |
|---|---:|---:|---:|---|
| `OPCODE` | `[63:58]` | 6 | 58 | Dominio y operación |
| `DTYPE` | `[57:54]` | 4 | 54 | Tipo de dato tensorial o `none` |
| `ACT` | `[53:50]` | 4 | 50 | Activación del epílogo o `none` |
| `NORM` | `[49:47]` | 3 | 47 | Normalización del epílogo o `none` |
| `DST` | `[46:41]` | 6 | 41 | Registro destino, base de dirección o identificador |
| `SRC1` | `[40:35]` | 6 | 35 | Primer operando fuente o base de dirección |
| `SRC2` | `[34:29]` | 6 | 29 | Segundo operando fuente o centinela `IMM` |
| `IMM_OFFSET` | `[28:0]` | 29 | 0 | Inmediato, offset, máscara o desplazamiento de salto |

Comprobación de anchura: `6 + 4 + 4 + 3 + 6 + 6 + 6 + 29 = 64` bits. Los
campos son disjuntos y cubren `[63:0]` sin solapamiento ni bits huérfanos.

### 1.1 Reglas de interpretación de campos

1. **Campos no usados:** si una instrucción no emplea `DTYPE`, `ACT`, `NORM`,
   `DST`, `SRC1`, `SRC2` o `IMM_OFFSET`, el campo **DEBE** ser cero. Un valor
   distinto de cero en un campo no usado (salvo el centinela `SRC2=0x3F`
   definido en §1.2) genera `TRAP_ILLEGAL_ENCODING`.
2. **`DTYPE`, `ACT`, `NORM`:** solo se admiten los códigos de §3 y solo en las
   instrucciones que los declaran. Un código reservado o no permitido para el
   opcode genera `TRAP_ILLEGAL_ENCODING`.
3. **`IMM_OFFSET`:** es un campo de 29 bits sin signo (`U29`, rango
   `0..0x1FFFFFFF`) salvo en `jmp`, `beq`, `bne` y `krn.act.if`, donde es un
   entero con signo en complemento a dos (`S29`, rango
   `-0x10000000..0x0FFFFFFF`) que representa un número de instrucciones
   (palabras de 8 bytes).
4. **Salto relativo:** para las cuatro instrucciones anteriores,
   `target = PC + 8 + S29(IMM_OFFSET) · 8`. El ensamblador calcula
   `(target - (PC + 8)) / 8`; el destino debe estar alineado a 8 y dentro de la
   SRAM local.
5. **Offset de memoria:** en `ld64`, `st64`, `tload`, `tstore`, `dma.pref`,
   `noc.tx`, `noc.rx`, `telem.rd` y `mmu.seal`, `IMM_OFFSET` es un offset de
   bytes `U29` que se suma sin signo al `SP` base:
   `EA = zero_extend_32(SPbase) + zero_extend_29(IMM_OFFSET)`.
6. **Inmediato escalar:** en `mov`, `add`, `sub` y `cmp`, el inmediato es
   `U29` y se extiende con ceros a 64 bits. Los bits `[63:29]` del operando
   resultante son cero. Para restar un inmediato se usa `add` con el
   complemento o se carga una constante de 64 bits desde SRAM con `ld64`.

### 1.2 Centinela de inmediato `0x3F`

En las instrucciones escalares que aceptan fuente registro o inmediato
(`mov`, `add`, `sub`, `cmp`):

- forma con registro fuente: `SRC2 = 0x00`, `IMM_OFFSET = 0`, el fuente está
  en `SRC1` (o `SRC2` para el segundo operando de `cmp`);
- forma con inmediato: `SRC2 = 0x3F`, `SRC1 = 0x00` en `mov` o el primer
  registro fuente en `add`/`sub`/`cmp`, y el valor está en `IMM_OFFSET`.

El código `0x3F` nunca es un registro. En cualquier otro opcode, `0x3F` en
`DST`, `SRC1` o `SRC2` es un código reservado y genera
`TRAP_ILLEGAL_ENCODING`.

---

## 2. Tabla completa de OPCODE (6 bits)

El dominio se determina por los dos bits más significativos del opcode:
`00` escalar (`0x00`..`0x0F`), `01` tensorial/memoria (`0x10`..`0x1F`),
`10` sistémico/NoC (`0x20`..`0x2F`) y `11` reservado para expansión futura
(`0x30`..`0x3F`).

### 2.1 Dominio escalar (`0x00`..`0x0F`)

| Hex | Binario (6 b) | Mnemónico | Operación |
|---:|:---:|---|---|
| `0x00` | `000000` | `nop` | Sin operación |
| `0x01` | `000001` | `mov` | Copia registro/inmediato/identificador a `R` o `SP` |
| `0x02` | `000010` | `add` | Suma de 64 bits módulo `2^64` |
| `0x03` | `000011` | `sub` | Resta de 64 bits módulo `2^64` |
| `0x04` | `000100` | `cmp` | Compara y actualiza `ZF` |
| `0x05` | `000101` | `jmp` | Salto incondicional relativo a `PC+8` |
| `0x06` | `000110` | `beq` | Salto relativo si `ZF = 1` |
| `0x07` | `000111` | `bne` | Salto relativo si `ZF = 0` |
| `0x08` | `001000` | `ld64` | Carga 64 bits desde SRAM local a `R` |
| `0x09` | `001001` | `st64` | Almacena 64 bits desde `R` a SRAM local |
| `0x0A` | `001010` | `iret` | Retorno del vector de traps |
| `0x0B` | `001011` | `halt` | Detiene el núcleo hasta reset o interrupción |
| `0x0C` | `001100` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x0D` | `001101` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x0E` | `001110` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x0F` | `001111` | reservado | `TRAP_ILLEGAL_ENCODING` |

### 2.2 Dominio tensorial y memoria (`0x10`..`0x1F`)

| Hex | Binario (6 b) | Mnemónico | Operación |
|---:|:---:|---|---|
| `0x10` | `010000` | `dma.pref` | Prefetch asíncrono de memoria global a SRAM local |
| `0x11` | `010001` | `tload` | Carga y desempaqueta tile SRAM en registro tensorial |
| `0x12` | `010010` | `tstore` | Empaqueta registro tensorial y lo guarda en SRAM |
| `0x13` | `010011` | `sys.mmul` | Producto matricial 64×64×64 |
| `0x14` | `010100` | `sys.fused` | Producto matricial + activación + normalización + cuantización |
| `0x15` | `010101` | `sys.attn` | Puntuaciones de atención `softmax(Q·Kᵀ/8)` |
| `0x16` | `010110` | `sync.mem` | Barrera de memoria local |
| `0x17` | `010111` | `sync.sys` | Barrera global de los 8 núcleos |
| `0x18` | `011000` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x19` | `011001` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1A` | `011010` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1B` | `011011` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1C` | `011100` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1D` | `011101` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1E` | `011110` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x1F` | `011111` | reservado | `TRAP_ILLEGAL_ENCODING` |

### 2.3 Dominio sistémico y NoC (`0x20`..`0x2F`)

| Hex | Binario (6 b) | Mnemónico | Operación |
|---:|:---:|---|---|
| `0x20` | `100000` | `noc.tx` | Envía trama NoC de 128 bytes a un clúster |
| `0x21` | `100001` | `noc.rx` | Recibe trama NoC de 128 bytes desde un clúster |
| `0x22` | `100010` | `sync.noc` | Espera finalización de transacciones NoC previas |
| `0x23` | `100011` | `telem.rd` | Captura ventana de telemetría como tile `.i4` en SRAM |
| `0x24` | `100100` | `krn.act.if` | Disparo condicional de kernel desde salida tensorial |
| `0x25` | `100101` | `mmu.seal` | Sella o aísla una página de 64 KiB (solo `C3`) |
| `0x26` | `100110` | `clk.gate` | Solicita gateo de reloj de un clúster |
| `0x27` | `100111` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x28` | `101000` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x29` | `101001` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2A` | `101010` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2B` | `101011` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2C` | `101100` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2D` | `101101` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2E` | `101110` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x2F` | `101111` | reservado | `TRAP_ILLEGAL_ENCODING` |

### 2.4 Extensión Hito 2 — QPU y supercálculo (`0x30`..`0x3F`)

El campo `OPCODE` tiene 6 bits, por lo que solo existen los códigos
`0x00`..`0x3F`. El Hito 2 reutiliza el cuarto dominio (`11xxxx`) de la
siguiente forma:

| Hex | Binario (6 b) | Mnemónico | Operación |
|---:|:---:|---|---|
| `0x30` | `110000` | `qpu.topo` | Abre/reinicia ventana coherente y configura topología del nodo QPU |
| `0x31` | `110001` | `qpu.gate` | Aplica puerta lógica QPU (modo en `ACT`: RX..PHASE) |
| `0x32` | `110010` | `qpu.meas` | Mide qubits seleccionados y escribe bits en tile `Td` |
| `0x33` | `110011` | `qpu.sync` | Cierra ventana coherente y valida `COHERENCE_NS` del perfil `.qprf` |
| `0x34` | `110100` | `math.fft` | FFT2D 64×64 compleja (código lógico solicitado `0x40`) |
| `0x35` | `110101` | `math.cordic` | CORDIC circular/hiperbólico (código lógico `0x41`) |
| `0x36` | `110110` | `math.pde` | Operador PDE: laplaciano o gradiente (código lógico `0x42`) |
| `0x37` | `110111` | `qpu.contract` | Contrae dos tensores cuánticos 8×8×8×8 (código lógico `0x43`) |
| `0x38` | `111000` | `bio.align` | Alineamiento local DP 64×64 (código lógico `0x44`) |
| `0x39` | `111001` | `bio.stoch` | Perturbación estocástica determinista de tensor (código lógico `0x45`) |
| `0x3A` | `111010` | `geo.pyth` | Norma/distancia/hipérbola (código lógico `0x46`) |
| `0x3B` | `111011` | `geo.vec` | Cruz, wedge, cuaternión o Bloch (código lógico `0x47`) |
| `0x3C` | `111100` | `geo.quad` | Forma cuadrática `vᵀ M v` a `ACCk` (código lógico `0x48`) |
| `0x3D` | `111101` | `geo.proj` | Proyección ortogonal/estereográfica (código lógico `0x49`) |
| `0x3E` | `111110` | reservado | `TRAP_ILLEGAL_ENCODING` |
| `0x3F` | `111111` | reservado | `TRAP_ILLEGAL_ENCODING` |

> **Nota de compatibilidad de códigos:** los códigos lógicos
> `0x40`..`0x49` solicitados para el bloque de supercálculo **no pueden
> codificarse literalmente** en un campo `OPCODE` de 6 bits (máximo `0x3F`).
> Para no romper el formato de 64 bits del Hito 1, se conserva el campo de 6
> bits y se materializan en `0x34`..`0x3D`, en el mismo orden. El ensamblador
> usa los mnemónicos (`math.fft`, ..., `geo.proj`) y el Apéndice C documenta
> la correspondencia y la codificación completa.

**Total Hito 2:** 41 opcodes asignados (27 originales + 4 QPU + 10
supercálculo/biología/geometría) y 23 códigos reservados. Los 27 códigos
originales del Hito 1 permanecen idénticos bit a bit.

---

## 3. Codificación de `DTYPE`, `ACT` y `NORM`

### 3.1 `DTYPE` (4 bits, `[57:54]`)

| Binario | Hex | Modificador | Significado |
|:---:|:---:|---|---|
| `0000` | `0x0` | sin modificador | `none` — instrucción no tensorial |
| `0001` | `0x1` | `.fp8` | `E4M3FN` de 8 bits (1 signo, 4 exponente sesgo 7, 3 mantisa) |
| `0010` | `0x2` | `.i8` | entero con signo de 8 bits, complemento a dos |
| `0011` | `0x3` | `.i4` | entero con signo de 4 bits empaquetado, complemento a dos |
| `0100` | `0x4` | `.t2` | ternario `{-1,0,+1}` empaquetado en 2 bits |
| `0101` | `0x5` | `.ci8` | complejo `i8`: Re en byte bajo, Im en byte alto (8192 B/tile) |
| `0110` | `0x6` | `.cfp16` | complejo `fp8 E4M3FN`×2: Re byte bajo, Im byte alto (8192 B/tile) |
| `0111`..`1111` | `0x7`..`0xF` | reservado | `TRAP_ILLEGAL_ENCODING` |

### 3.2 `ACT` (4 bits, `[53:50]`)

| Binario | Hex | Modificador | Función |
|:---:|:---:|---|---|
| `0000` | `0x0` | ausente | `none` — identidad |
| `0001` | `0x1` | `.relu` | `max(x, 0)` |
| `0010` | `0x2` | `.silu` | `x / (1 + exp(-x))` |
| `0011` | `0x3` | `.gelu` | `0.5 · x · (1 + erf(x / sqrt(2)))` |
| `0100` | `0x4` | contextual | `qpu.gate.rx` o modo de `math.cordic`/`geo.*` |
| `0101` | `0x5` | contextual | `qpu.gate.ry` |
| `0110` | `0x6` | contextual | `qpu.gate.rz` |
| `0111` | `0x7` | contextual | `qpu.gate.h` |
| `1000` | `0x8` | contextual | `qpu.gate.cnot` |
| `1001` | `0x9` | contextual | `qpu.gate.cz` |
| `1010` | `0xA` | contextual | `qpu.gate.phase` |
| `1011`..`1111` | `0xB`..`0xF` | reservado | `TRAP_ILLEGAL_ENCODING` |

Los códigos `0x4`..`0xA` solo son válidos en `qpu.gate` y en las
instrucciones de supercálculo/geometría que los reutilizan como modo
(Apéndices A–C). En `sys.fused` siguen siendo inválidos. La misma regla
contextual se aplica a `NORM` (bits de modo `0..7`) en las nuevas
instrucciones, nunca en `sys.fused`, donde `0x3`..`0x7` están reservados.

### 3.3 `NORM` (3 bits, `[49:47]`)

| Binario | Hex | Modificador | Función (por fila `i`, columnas `j=0..63`) |
|:---:|:---:|---|---|
| `000` | `0x0` | ausente | `none` — identidad |
| `001` | `0x1` | `.rms` | `x_ij / sqrt((1/64)·Σ_k x_ik² + 2^-12)` |
| `010` | `0x2` | `.ln` | `(x_ij − μ_i) / sqrt((1/64)·Σ_k (x_ik−μ_i)² + 2^-12)`, `μ_i=(1/64)Σ_k x_ik` |
| `011`..`111` | `0x3`..`0x7` | reservado | `TRAP_ILLEGAL_ENCODING` |

Orden normativo del epílogo en `sys.fused`:
`GEMM → ACT → NORM → cuantización`. La norma se aplica con `ε = 2^-12` y
redondeo al más cercano, empates a par, según `01_arquitectura.md` §7.1.

---

## 4. Codificación de registros (6 bits)

### 4.1 Tabla de códigos

| Rango | Cantidad | Registros | Tipo | Ancho lógico |
|---|---:|---|---|---|
| `0x00`..`0x0F` | 16 | `R0`..`R15` | escalar | 64 bits |
| `0x10`..`0x17` | 8 | `SP0`..`SP7` | puntero SRAM | 32 bits, `[31:21]=0` |
| `0x18`..`0x1F` | 8 | `T0`..`T7` | tensorial | 64×64 |
| `0x20`..`0x23` | 4 | `ACC0`..`ACC3` | acumulador | 64×64×32 bits |
| `0x24`..`0x2F` | 12 | reservado | — | `TRAP_ILLEGAL_ENCODING` |
| `0x30`..`0x33` | 4 | `C0`..`C3` | identificador NoC | constante 0..3 |
| `0x34`..`0x3E` | 11 | reservado | — | `TRAP_ILLEGAL_ENCODING` |
| `0x3F` | 1 | centinela `IMM` | solo `SRC2` en formas inmediatas | — |

La codificación es posicional: `R_n = 0x00 + n`, `SP_n = 0x10 + n`,
`T_n = 0x18 + n`, `ACC_n = 0x20 + n`, `C_n = 0x30 + n`. Cada registro tiene un
único código y los rangos no se solapan.

### 4.2 Reglas de tipo por campo

- `DST` acepta `R` o `SP` en `mov`; `R` en `add`/`sub`/`ld64`; `T` o `ACC`
  en `sys.mmul`; `T` en `tload`/`sys.fused`/`sys.attn`/`krn.act.if`; `SP` como
  base en `st64`/`tstore`/`dma.pref`/`noc.rx`/`telem.rd`/`mmu.seal`; `C` como
  destino en `noc.tx`/`clk.gate`.
- `SRC1` acepta `R`/`SP`/`C` en `mov` (solo `R`/`SP` si `DST` es `SP`); `R`
  en `add`/`sub`/`cmp`; `SP` como base en `ld64`/`tload`/`noc.tx`; `T` en
  `tstore`/`sys.*`/`krn.act.if`; `C` como origen en `noc.rx`; `SP` como base
  en `dma.pref`/`telem.rd`/`mmu.seal`.
- `SRC2` acepta `R` en `add`/`sub`/`cmp` (registro); `0x3F` (inmediato) en
  esas mismas instrucciones y en `mov`; `T` en `sys.mmul`/`sys.fused`/
  `sys.attn`; `R` en `dma.pref` (longitud) y `cmp`; en el resto debe ser `0`.
- Un código de registro de la clase equivocada para el campo (por ejemplo `T2`
  en `DST` de `add`) genera `TRAP_ILLEGAL_ENCODING`. Un registro reservado
  también.

---

## 5. Codificación completa instrucción por instrucción

Convenciones de la tabla:

- `Rd`, `Ra`, `Rb`, `Rs`, `Rn` son códigos de `R`; `SPx` de `SP`; `Td`, `Ta`,
  `Tb`, `Ts`, `Tn` de `T`; `ACCk` de `ACC`; `Cx` de `C`.
- `U29(x)` es el valor sin signo de 29 bits de `x`; `S29(x)` es el valor con
  signo de 29 bits de un desplazamiento en palabras de 8 bytes.
- `Rsrc`/`Rlen`/`Rpolicy`/`Rmask`/`Rthr`/`Rsel`/`Rglobal` son códigos de `R`.
- En todas las filas, `OPCODE` ocupa `[63:58]` con el valor de §2; los campos
  no listados como usados son cero.
- Las formas con `#imm` usan `SRC2=0x3F` y `IMM_OFFSET=U29(imm)`; las formas
  con registro usan `IMM_OFFSET=0`.

### 5.1 Dominio escalar

| Opcode | Ensamblador | `DTYPE` | `ACT` | `NORM` | `DST` | `SRC1` | `SRC2` | `IMM_OFFSET` | Semántica / trap |
|---:|---|---:|---:|---:|---|---|---|---|---|
| `0x00` | `nop` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | No altera estado; `PC ← PC+8` |
| `0x01` | `mov Rd, Rs` | 0 | 0 | 0 | `Rd` | `Rs` | 0 | 0 | `R[D] ← R[S]` |
| `0x01` | `mov Rd, SPs` | 0 | 0 | 0 | `Rd` | `SPs` | 0 | 0 | `R[D] ← zero_extend_32(SP[S])` |
| `0x01` | `mov Rd, Cx` | 0 | 0 | 0 | `Rd` | `Cx` | 0 | 0 | `R[D] ← x` (0..3) |
| `0x01` | `mov Rd, #imm` | 0 | 0 | 0 | `Rd` | `0x00` | `0x3F` | `U29(imm)` | `R[D] ← zero_extend_64(imm)` |
| `0x01` | `mov SPd, SPs` / `mov SPd, Rs` | 0 | 0 | 0 | `SPd` | `SPs`/`Rs` | 0 | 0 | `SP[D] ← low32(src)`; exige `src[63:21]=0`; si no `TRAP_SRAM_BOUNDS` |
| `0x01` | `mov SPd, #imm` | 0 | 0 | 0 | `SPd` | `0x00` | `0x3F` | `U29(imm)` | `SP[D] ← imm`; `imm > 0x1FFFFF` → `TRAP_SRAM_BOUNDS` |
| `0x02` | `add Rd, Ra, Rb` | 0 | 0 | 0 | `Rd` | `Ra` | `Rb` | 0 | `R[D] ← (R[A]+R[B]) mod 2^64` |
| `0x02` | `add Rd, Ra, #imm` | 0 | 0 | 0 | `Rd` | `Ra` | `0x3F` | `U29(imm)` | `R[D] ← (R[A]+imm) mod 2^64` |
| `0x03` | `sub Rd, Ra, Rb` | 0 | 0 | 0 | `Rd` | `Ra` | `Rb` | 0 | `R[D] ← (R[A]−R[B]) mod 2^64` |
| `0x03` | `sub Rd, Ra, #imm` | 0 | 0 | 0 | `Rd` | `Ra` | `0x3F` | `U29(imm)` | `R[D] ← (R[A]−imm) mod 2^64` |
| `0x04` | `cmp Ra, Rb` | 0 | 0 | 0 | `0x00` | `Ra` | `Rb` | 0 | `ZF ← (R[A]==R[B])`; no escribe registro |
| `0x04` | `cmp Ra, #imm` | 0 | 0 | 0 | `0x00` | `Ra` | `0x3F` | `U29(imm)` | `ZF ← (R[A]==zero_extend_64(imm))` |
| `0x05` | `jmp etiqueta` | 0 | 0 | 0 | 0 | 0 | 0 | `S29(off)` | `PC ← PC+8+off·8` |
| `0x06` | `beq etiqueta` | 0 | 0 | 0 | 0 | 0 | 0 | `S29(off)` | Si `ZF=1`: `PC ← PC+8+off·8`; si no `PC ← PC+8` |
| `0x07` | `bne etiqueta` | 0 | 0 | 0 | 0 | 0 | 0 | `S29(off)` | Si `ZF=0`: salto; si no `PC ← PC+8` |
| `0x08` | `ld64 Rd, [SPx, #off]` | 0 | 0 | 0 | `Rd` | `SPx` | 0 | `U29(off)` | `R[D] ← mem64[EA]`; EA alineada a 8; permisos de página |
| `0x09` | `st64 [SPx, #off], Rs` | 0 | 0 | 0 | `SPx` | `Rs` | 0 | `U29(off)` | `mem64[EA] ← R[S]`; EA alineada a 8; escritura prohibida en `SEALED`/`ISOLATED` |
| `0x0A` | `iret` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Solo con `TRAP_DEPTH=1`; `PC ← EPC`, `TRAP_DEPTH ← 0` |
| `0x0B` | `halt` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Núcleo en `HALTED` hasta reset/interrupción |

### 5.2 Dominio tensorial y memoria

| Opcode | Ensamblador | `DTYPE` | `ACT` | `NORM` | `DST` | `SRC1` | `SRC2` | `IMM_OFFSET` | Semántica / trap |
|---:|---|---:|---:|---:|---|---|---|---|---|
| `0x10` | `dma.pref [SPx, #off], Rglobal, Rlen` | 0 | 0 | 0 | `SPx` | `Rglobal` | `Rlen` | `U29(off)` | DMA asíncrono de `R[Rlen]` bytes desde `R[Rglobal]` a `EA`; alineación 64; `Rlen ∈ [64, 2 MiB]` y múltiplo de 64, si no `TRAP_ILLEGAL_DATA`; destino fuera de SRAM `TRAP_SRAM_BOUNDS`; página sin escritura `TRAP_MMU_FAULT`; `sync.mem` para completar |
| `0x11` | `tload.dtype Td, [SPx, #off]` | `dtype` | 0 | 0 | `Td` | `SPx` | 0 | `U29(off)` | Carga tile empaquetado de `size(dtype)` bytes en `EA`; alineación 256; `tag[Td]←dtype`; datos inválidos → `TRAP_ILLEGAL_DATA` |
| `0x12` | `tstore.dtype [SPx, #off], Ts` | `dtype` | 0 | 0 | `SPx` | `Ts` | 0 | `U29(off)` | Exige `tag[Ts]==dtype`; empaqueta y escribe `size(dtype)` bytes en `EA`; alineación 256; permisos de escritura |
| `0x13` | `sys.mmul.dtype DST, Ta, Tb` | `dtype` | 0 | 0 | `Td` o `ACCk` | `Ta` | `Tb` | 0 | `C=Ta·Tb`; si `DST=T`: cuantiza `C` a `Td`, `ACC0` guarda crudo; si `DST=ACCk`: guarda crudo en `ACCk` |
| `0x14` | `sys.fused.dtype[.act][.norm] Td, Ta, Tb` | `dtype` | `act` | `norm` | `Td` | `Ta` | `Tb` | 0 | `C=Ta·Tb` en `ACC0`; `Td←cuantiza(NORM(ACT(C)))`; sin escritura intermedia en SRAM |
| `0x15` | `sys.attn.dtype Td, Tq, Tk` | `dtype` | 0 | 0 | `Td` | `Tq` | `Tk` | 0 | `ACC1←Tq·Tkᵀ`; `Td←cuantiza(softmax(ACC1/8))` por filas |
| `0x16` | `sync.mem` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Barrera local: completa y ordena memoria/DMA/telemetría/tensores previos |
| `0x17` | `sync.sys` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Barrera global de los 8 núcleos |

### 5.3 Dominio sistémico y NoC

| Opcode | Ensamblador | `DTYPE` | `ACT` | `NORM` | `DST` | `SRC1` | `SRC2` | `IMM_OFFSET` | Semántica / trap |
|---:|---|---:|---:|---:|---|---|---|---|---|
| `0x20` | `noc.tx Cdest, [SPx, #off]` | 0 | 0 | 0 | `Cdest` | `SPx` | 0 | `U29(off)` | Encola trama de 128 B desde `EA` hacia `Cdest`; alineación 128; lectura de `SEALED` permitida, `ISOLATED` no |
| `0x21` | `noc.rx [SPx, #off], Csrc` | 0 | 0 | 0 | `SPx` | `Csrc` | 0 | `U29(off)` | Espera y escribe trama de 128 B de `Csrc` en `EA`; alineación 128; escritura prohibida en `SEALED`/`ISOLATED` |
| `0x22` | `sync.noc` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Espera confirmación de `noc.tx` y fin de `noc.rx` previos |
| `0x23` | `telem.rd [SPx, #off], Rsel` | 0 | 0 | 0 | `SPx` | `Rsel` | 0 | `U29(off)` | Captura ventana `R[Rsel][15:0]` como tile `.i4` de 2048 B en `EA`; `R[Rsel][63:16]` debe ser cero, si no `TRAP_ILLEGAL_DATA`; alineación 256; escritura prohibida en `SEALED`/`ISOLATED` |
| `0x24` | `krn.act.if Tn, Rthr, etiqueta` | 0 | 0 | 0 | `Tn` | `Rthr` | 0 | `S29(off)` | Si `max_{i,j}|Tn[i,j]| > R[Rthr]` (comparación real, `Rthr` con signo 64 b): `PC←PC+8+off·8`; si no `PC←PC+8`; no modifica `ZF` |
| `0x25` | `mmu.seal [SPx, #off], Rpolicy` | 0 | 0 | 0 | `SPx` | `Rpolicy` | 0 | `U29(off)` | **Solo `C3`**; aplica política de `R[Rpolicy]` a la página de `EA`; `CLUSTER_ID!=3` → `TRAP_PRIV_VIOLATION` |
| `0x26` | `clk.gate Cx, Rmask` | 0 | 0 | 0 | `Cx` | `Rmask` | 0 | 0 | Solicita gateo de dominios de `Cx` según `R[Rmask][3:0]`; ver §7.4 |

### 5.4 Modificadores ensamblables y validación

| Instrucción | `.dtype` | `.act` | `.norm` | Modificadores obligatorios | Modificadores prohibidos |
|---|---|---|---|---|---|
| `tload`, `tstore` | Exactamente uno de `.fp8/.i8/.i4/.t2` | No | No | `.dtype` | `.act`, `.norm` |
| `sys.mmul` | Exactamente uno | No | No | `.dtype` | `.act`, `.norm` |
| `sys.fused` | Exactamente uno | Cero o uno | Cero o uno | `.dtype` | duplicados |
| `sys.attn` | Exactamente uno | No | No | `.dtype` | `.act`, `.norm` |
| Resto | No | No | No | ninguno | `.fp8/.i8/.i4/.t2/.relu/.silu/.gelu/.rms/.ln` |

El ensamblador puede aceptar los modificadores de `sys.fused` en cualquier
orden (por ejemplo `.i4.relu.rms` o `.i4.rms.relu`), pero cada uno se codifica
en su campo propio: `DTYPE`, `ACT`, `NORM`. La ausencia de `.act` o `.norm`
codifica `0000` o `000` (identidad). Un modificador duplicado, ausente cuando
es obligatorio o no permitido es error de ensamblado; si se fuerza su
codificación, el hardware genera `TRAP_ILLEGAL_ENCODING`.

### 5.5 Políticas de `mmu.seal` y `clk.gate`

`mmu.seal` lee `Rpolicy = R[SRC1]`:

| Bits | Campo | Regla |
|---:|---|---|
| 0 | `MMU_SEAL` | Página a `SEALED`; idempotente si ya está `SEALED`; no reabre `ISOLATED` |
| 1 | `MMU_ISOLATE` | Página a `ISOLATED`; idempotente si ya está `ISOLATED` |
| 2 | `MMU_FLUSH` | Opcional; invalida ventanas DMA/NoC de la página antes del cambio |
| 3..63 | reservado | Deben ser cero; si no, `TRAP_ILLEGAL_DATA` |

Exactamente uno de los bits 0 y 1 debe ser 1. `EA` debe ser inicio de página
(`EA[15:0] == 0`) y `EA + 0x10000 <= 0x200000`; si no, `TRAP_ALIGNMENT` o
`TRAP_SRAM_BOUNDS`. Cualquier intento de `mmu.seal` con `CLUSTER_ID != 3`
produce `TRAP_PRIV_VIOLATION` antes de leer la política o la página.

`clk.gate` lee `Rmask = R[SRC1]`:

| Bits | Dominio |
|---:|---|
| 0 | Núcleos escalares del clúster |
| 1 | Datapath tensorial / arreglo sistólico |
| 2 | Interfaz NoC |
| 3 | Controlador de SRAM |
| 4..63 | Deben ser cero (`TRAP_ILLEGAL_DATA`) |

`Rmask[3:0]` no puede ser `0` (`TRAP_ILLEGAL_DATA`). Si `CLUSTER_ID != 3` y
`Cx != CLUSTER_ID`, `TRAP_PRIV_VIOLATION`. El gateo efectivo ocurre después de
retirar la instrucción; el clúster despierta por interrupción, trama NoC o
reset.

---

## 6. Empaquetado de tensores en SRAM

Un tile tensorial de 64×64 ocupa bytes contiguos en orden **row-major** (fila
`i` de 0 a 63, columna `j` de 0 a 63), sin relleno entre filas. La dirección
base debe estar alineada a 256 bytes. Sea `base = EA`:

| `DTYPE` | Bytes por elemento | Bytes por fila | Bytes por tile | Fórmula de localización |
|---|---:|---:|---:|---|
| `.fp8` | 1 | 64 | 4096 | `base + 64·i + j` |
| `.i8` | 1 | 64 | 4096 | `base + 64·i + j` |
| `.i4` | 0,5 | 32 | 2048 | byte `base + 32·i + floor(j/2)`; nibble bajo si `j` par, alto si `j` impar |
| `.t2` | 0,25 | 16 | 1024 | byte `base + 16·i + floor(j/4)`; campo de 2 bits en `[2·(j mod 4)+1 : 2·(j mod 4)]` |

### 6.1 `.fp8` (`E4M3FN`)

```text
bit 7: signo S
bits 6:3: exponente E (4 bits, sesgo 7)
bits 2:0: mantisa M (3 bits)
```

- `E = 0`: subnormal `(-1)^S · (M/8) · 2^-6 = (-1)^S · M · 2^-9` (incluye `±0`).
- `1 <= E <= 15`: normal `(-1)^S · 2^(E-7) · (1 + M/8)`.
- `E=15, M=7` (`0x7F` y `0xFF`): NaN reservado; `tload` genera
  `TRAP_ILLEGAL_DATA`.
- No hay infinitos. El máximo finito es `448` (`0x7E`), el mínimo positivo
  subnormal es `2^-9`. La cuantización satura a `±448` y nunca emite NaN.

### 6.2 `.i8`

Un byte por elemento en complemento a dos: `0x00..0x7F` = `0..127`,
`0x80..0xFF` = `-128..-1`.

### 6.3 `.i4`

Dos elementos por byte: el elemento de columna par `j=2m` ocupa el nibble bajo
`[3:0]` y el de columna impar `j=2m+1` ocupa el nibble alto `[7:4]`. Cada
nibble es complemento a dos de 4 bits: `0x0..0x7` = `0..7`, `0x8..0xF` =
`-8..-1`. Los 16 valores son legales.

### 6.4 `.t2`

Cuatro elementos por byte; el elemento `j` dentro del byte se ubica en los bits
`[2r+1 : 2r]` con `r = j mod 4`:

| Código 2 b | Valor |
|:---:|---:|
| `00` | `0` |
| `01` | `+1` |
| `11` | `-1` |
| `10` | reservado — `TRAP_ILLEGAL_DATA` en `tload` |

`tstore` emite únicamente `00`, `01` y `11`. Un tile `.t2` nunca contiene
`10`; si se detecta durante `tload`, la carga es precisa y no modifica el
registro destino.

### 6.5 Chequeos de `tload` / `tstore`

1. `EA[7:0] == 0` (alineación 256); si no, `TRAP_ALIGNMENT`.
2. `EA + tile_bytes(dtype) <= 0x200000`; si no, `TRAP_SRAM_BOUNDS`.
3. Todas las páginas tocadas deben permitir lectura (`tload`) o escritura
   (`tstore`); si no, `TRAP_MMU_FAULT`.
4. `tstore` exige `tag[Tsrc] == dtype`; si no, `TRAP_ILLEGAL_DATA`.
5. En `tload`, si algún dato empaquetado es inválido (`0x7F/0xFF` en `.fp8`,
   `10` en `.t2`) se genera `TRAP_ILLEGAL_DATA` sin escribir `Td`.

---

## 7. Ejemplos de codificación verificados

### 7.1 `sys.fused.i4.relu.rms T3, T1, T0`

```text
OPCODE = 0x14  = 010100
DTYPE  = 0x3   = 0011   (.i4)
ACT    = 0x1   = 0001   (.relu)
NORM   = 0x1   = 001    (.rms)
DST    = T3    = 011011
SRC1   = T1    = 011001
SRC2   = T0    = 011000
IMM    = 0     = 00000000000000000000000000000

bits: 010100 0011 0001 001 011011 011001 011000 00000000000000000000000000000
hex : 0x50C4_B6CB_0000_0000   (campos: [63:58]=0x14, [57:54]=0x3, [53:50]=0x1,
                                [49:47]=0x1, [46:41]=0x1B, [40:35]=0x19, [34:29]=0x18)
```

### 7.2 `krn.act.if T3, R4, etiqueta` con desplazamiento `+5` palabras

```text
OPCODE = 0x24  = 100100
DTYPE  = 0      = 0000
ACT    = 0      = 0000
NORM   = 0      = 000
DST    = T3     = 011011
SRC1   = R4     = 000100
SRC2   = 0      = 000000
IMM    = +5     = 00000000000000000000000000101   (S29; 29 bits)

bits: 100100 0000 0000 000 011011 000100 000000 00000000000000000000000000101
hex : 0x9000_3620_0000_0005
```

### 7.3 `mmu.seal [SP1, #0], R8`

```text
OPCODE = 0x25 = 100101; DTYPE=ACT=NORM=0
DST = SP1 = 010000; SRC1 = R8 = 001000; SRC2 = 000000; IMM = 0
binary: 100101 0000 0000 000 010000 001000 000000 00000000000000000000000000000
hex   : 0x9400_2040_0000_0000
```

### 7.4 `noc.tx C0, [SP0, #0x800]`

```text
OPCODE = 0x20 = 100000; DTYPE=ACT=NORM=0
DST = C0 = 110000; SRC1 = SP0 = 010000; SRC2 = 000000; IMM = 0x800
binary: 100000 0000 0000 000 110000 010000 000000 00000000000000000100000000000
hex   : 0x8000_6080_0000_0800
```

### 7.5 Reglas de verificación automática

Un verificador de codificación debe comprobar:

1. `popcount` de cada máscara de campo = ancho y OR de todas las máscaras =
   `0xFFFF_FFFF_FFFF_FFFF` (sin bits huérfanos ni solapados);
2. los 27 opcodes asignados son únicos y los 37 restantes están marcados como
   reservados;
3. los códigos de `DTYPE`, `ACT`, `NORM` y registro no se solapan entre clases;
4. cada fila de §5 usa solo campos permitidos y los campos no usados son cero;
5. las instrucciones de ejemplo de §7 se reensamblan al mismo valor de 64 bits.


---

## Apéndice A — Extensión tensorial compleja y QPU (Hito 2)

### A.1 `DTYPE` complejos: `.ci8` y `.cfp16`

| `DTYPE` | Código | Elemento | Empaquetado en SRAM | Tile 64×64 |
|---|---:|---|---|---:|
| `.ci8` | `0x5` | `Re: i8`, `Im: i8` (complemento a dos) | 2 bytes por elemento: byte bajo `Re`, byte alto `Im` | 8192 B |
| `.cfp16` | `0x6` | `Re: fp8 E4M3FN`, `Im: fp8 E4M3FN` | 2 bytes por elemento: byte bajo `Re`, byte alto `Im` | 8192 B |

- `tile_bytes(ci8) = tile_bytes(cfp16) = 64·64·2 = 8192` bytes.
- `tload.ci8/tload.cfp16` y `tstore.ci8/tstore.cfp16` exigen alineación de
  `EA` a 256 bytes y respetan las páginas `SEALED`/`ISOLATED`.
- `sys.mmul` y `sys.fused` con `DTYPE=.ci8/.cfp16` realizan GEMM complejo
  (`(a+bi)(c+di)`) y cuantizan Re/Im por separado al `DTYPE` de salida.
- `E4M3FN` reserva `0x7F`/`0xFF` como NaN: cargar ese byte en `tload` produce
  `TRAP_ILLEGAL_DATA`; el cuantizador satura a `±448` y redondea empate a par.

### A.2 Dominio QPU (`0x30`..`0x33`)

| Opcode | Ensamblador | `DTYPE/ACT/NORM` | `DST` | `SRC1` | `SRC2` | `IMM_OFFSET` | Semántica |
|---:|---|---|---|---|---|---|---|
| `0x30` | `qpu.topo [SPx, #off], Rcfg` | 0/0/0 | `SPx` | `Rcfg` | 0 | `U29(off)` | Exige perfil QPU (`.qprf`, sustrato ≠ silicon); reinicia el estado a `|0…0>` y abre ventana; `Rcfg[3:0]` modo de topología; en `fixed_lattice` (criogénico) `cfg` debe ser 0; consume `TOPO_NS` |
| `0x31` | `qpu.gate.<g> Q0[, Q1][, #θ]` | 0/`g`/0 | `Q0` | `Q1` | 0 | `S29(θ_mrad)` | Puerta lógica; `g` en `ACT`: `RX=4`, `RY=5`, `RZ=6`, `H=7`, `CNOT=8`, `CZ=9`, `PHASE=10`. Se descompone en puertas nativas del sustrato; latencia = `native_count(g)·GATE_NS`; exige ventana abierta |
| `0x32` | `qpu.meas Td, Rmask` | 0/0/0 | `Td` | `Rmask` | 0 | 0 | Mide qubits con bit a 1 en `Rmask[7:0]`; colapsa el estado, escribe resultados `0/1` en `Td.re[0..7]`, `tag[Td]=I4`; consume `READOUT_NS`; puede inyectar ruido con `--inject-qpu-noise` |
| `0x33` | `qpu.sync` | 0/0/0 | 0 | 0 | 0 | 0 | Cierra la ventana coherente (también el tiempo de CPU consume presupuesto) y valida `elapsed_ns ≤ COHERENCE_NS`; si lo excede → `TRAP_COHERENCE_EXCEEDED` |

- Los operandos `Q0..Q7` ocupan los 3 bits bajos de `DST`/`SRC1`; no son
  registros arquitectónicos `R/SP/T/ACC/C`.
- `qpu.gate.h Q0`, `qpu.gate.cnot Q0, Q1`, `qpu.gate.cz Q0, Q1` y
  `qpu.gate.phase Q0, Q1, #θ`; las rotaciones usan `#θ` en milirradianes.
- El nodo coprocesador se direcciona como `C_QPU`: código lógico `0x04` en
  `SRC1`/`DST` de `noc.tx`/`noc.rx`/`clk.gate` extendidos. No es un código de
  registro general y nunca se codifica como `0x34` (que sería ambiguo con la
  tabla de registros).
- Perfiles `.qprf` (texto `clave=valor`): `name`, `substrate`
  (`silicon|rubidium|photonic|cryogenic`), `mobility`
  (`dynamic_tweezers|stream_pipeline|fixed_lattice`), `COHERENCE_NS`,
  `GATE_NS`, `READOUT_NS`, `TOPO_NS`, `MAX_QUBITS≤8`, `NATIVE` (lista
  `RX,RY,RZ,H,CNOT,CZ,PHASE`).

### A.3 Costes del modelo de referencia

| Operación | Ciclos / ns | Nota |
|---|---:|---|
| `tload` aislado | 16 ciclos | `tload` inmediatamente tras otro `tload` con distinto `Td`: 1 ciclo (burst) |
| `tload` en burst | 1 ciclo | ahorro de 15 ciclos por par agrupado |
| `sys.mmul` | 64 ciclos | `ACC0` guarda crudo |
| `sys.fused` | 68 ciclos | ahorra 20 ciclos frente a `mmul` (64) + epílogo separado (24) |
| `qpu.topo` | `TOPO_NS` | p. ej. 420 ns Rubidio, 90 ns Fotónica |
| `qpu.gate` | `native_count(g)·GATE_NS` | Rubidio: `H/CNOT/RY=3/4/3` nativas; Fotónica: `1/3/3`; Criogénico: 1 |
| `qpu.meas` | `READOUT_NS` | 180 ns Rubidio, 60 ns Fotónica |
| `qpu.sync` | 1 ciclo | valida `COHERENCE_NS` |
| `math.fft` | 4096 ciclos | 64 filas + 64 columnas radix-2 |
| `math.cordic` | 64 ciclos | rotación/hipérbola sobre tile |
| `math.pde` | 2048 ciclos | laplaciano o gradiente 64×64 |
| `qpu.contract` | 1024 ciclos | contracción 8×8×8×8 |
| `bio.align` | 2048 ciclos | DP local 64×64, match +2, mismatch −1, gap −2 |
| `bio.stoch` | 512 ciclos | perturbación LCG determinista |
| `geo.pyth` | 128 ciclos | norma/distancia/hipérbola |
| `geo.vec` | 128 ciclos | cruz/wedge/cuaternión/Bloch |
| `geo.quad` | 512 ciclos | forma cuadrática a `ACCk.re[0]` |
| `geo.proj` | 256 ciclos | proyección ortogonal o estereográfica |

---

## Apéndice B — Supercálculo, biología y geometría compleja

Los diez opcodes del bloque lógico `0x40`..`0x49` se materializan en
`0x34`..`0x3D` (ver §2.4 y Apéndice C). Campos no usados = 0.

| Lógico | Físico | Mnemónico ensamblador | `DTYPE` | `ACT` / modo | `NORM` | `DST` | `SRC1` | `SRC2` | `IMM` | Semántica |
|---:|---:|---|---|---|---|---|---|---|---|---|
| `0x40` | `0x34` | `math.fft[.ci8|.cfp16] Td, Ts` | `.ci8`/`.cfp16` | 0 | 0 | `Td` | `Ts` | 0 | 0 | FFT2D 64×64 (filas y columnas); salida real/im en `Td`, `tag[Td]=dtype` |
| `0x41` | `0x35` | `math.cordic[.circ|.hyp][.ci8|.cfp16] Td, Ts, Rθ` | `.ci8`/`.cfp16` (def. `.cfp16`) | `0=circ`,`1=hyp` | 0 | `Td` | `Ts` | `Rθ` | 0 | Rota cada elemento por `θ=Rext[31:0]` mrad; modo `hyp`: `(cosh θ, sinh θ)` en `Td.re[0..1]` |
| `0x42` | `0x36` | `math.pde[.lap|.grad][.dtype] Td, [SPx, #off]` | def. `.fp8` | `1=lap`,`2=grad` | 0 | `Td` | `SPx` | 0 | `U29(off)` | Carga tile en `EA` y aplica laplaciano (borde replicado) o magnitud de gradiente |
| `0x43` | `0x37` | `qpu.contract[.cfp16|.ci8] Td, Ta, Tb` | def. `.cfp16` | 0 | 0 | `Td` | `Ta` | `Tb` | 0 | Producto exterior/contracción 8×8×8×8 compleja en `Td` |
| `0x44` | `0x38` | `bio.align.i8 Td, Ta, Tb` | def. `.i8` | 0 | 0 | `Td` | `Ta` | `Tb` | 0 | Alineamiento local de secuencias de 64 símbolos (primeros 64 elementos de `Ta`,`Tb`); escribe matriz DP 64×64 en `Td` |
| `0x45` | `0x39` | `bio.stoch[.dtype] Td, Ts, Rseed` | def. `.cfp16` | 0 | 0 | `Td` | `Ts` | `Rseed` | 0 | Copia `Ts` y suma ruido uniforme determinista `±0.01` con semilla `Rseed[31:0]` |
| `0x46` | `0x3A` | `geo.pyth[.norm|.dist|.hyp] Td, Ta[, Tb]` | `.fp8` (salida) | `0=norm`,`1=dist`,`2=hyp` | 0 | `Td` | `Ta` | `Tb` (modo>0) | 0 | `Td.re[0]=‖a‖`, `‖a−b‖` o `acosh(1+‖a−b‖²/2)` |
| `0x47` | `0x3B` | `geo.vec[.cross|.wedge|.quat|.bloch] Td, Ta[, Tb]` | `.fp8` | `1..4` | 0 | `Td` | `Ta` | `Tb` (salvo bloch) | 0 | Cruz 3D, wedge 3×3, rotación por cuaternión o matriz densidad 2×2 desde vector de Bloch |
| `0x48` | `0x3C` | `geo.quad ACCk, Ta, Tb` | 0 | 0 | 0 | `ACCk` | `Ta` | `Tb` | 0 | `ACCk.re[0] = aᵀ M b` (tensor `Ta` como vector y `Tb` como matriz 64×64) |
| `0x49` | `0x3D` | `geo.proj[.ortho|.stereo] Td, Ta[, Tb]` | `.fp8` | `1=ortho`,`2=stereo` | 0 | `Td` | `Ta` | `Tb` (ortho) | 0 | `a − proj_b(a)` o proyección estereográfica `(x/(1−z), y/(1−z))` |

Notas de determinismo: todas las operaciones usan aritmética `f32` del
modelo Golden y no consumen estado no especificado; `bio.stoch` usa un LCG
`seed = seed·1664525 + 1013904223`. Los ciclos exactos por instrucción están
en el Apéndice A.3 y se verifican en `asm/holle-isa-core/tests/hito2.rs`.

---

## Apéndice C — Correspondencia de códigos lógicos `0x40..0x49`

El formato de instrucción del Hito 1 fija `OPCODE` en **6 bits**
(`[63:58]`), con rango `0x00..0x3F`. Por tanto, los códigos lógicos
`0x40..0x49` **no caben** en el campo y no existe una codificación literal
bit-compatible que los use. Decisión del Hito 2:

| Código lógico solicitado | Código físico 6-bit | Mnemónico |
|---:|---:|---|
| `0x40` | `0x34` | `math.fft` |
| `0x41` | `0x35` | `math.cordic` |
| `0x42` | `0x36` | `math.pde` |
| `0x43` | `0x37` | `qpu.contract` |
| `0x44` | `0x38` | `bio.align` |
| `0x45` | `0x39` | `bio.stoch` |
| `0x46` | `0x3A` | `geo.pyth` |
| `0x47` | `0x3B` | `geo.vec` |
| `0x48` | `0x3C` | `geo.quad` |
| `0x49` | `0x3D` | `geo.proj` |

Con esta asignación se preservan intactos los 27 opcodes del Hito 1, se
reservan `0x30..0x33` para QPU, se usa `0x34..0x3D` para el bloque de
supercálculo/biología/geometría y quedan `0x3E..0x3F` reservados. Cualquier
palabra con código fuera de las tablas de §2 produce
`TRAP_ILLEGAL_ENCODING`.

### C.1 Formato `.himg` y Circuit-Flow (referencia de implementación)

- `.himg` (little-endian): cabecera de 80 B con `HOLL`, versión 1, tamaño de
  cabecera 80, perfil ASCII de 32 B, `entry_pc`, `code_base`, `code_words`,
  `flags` (bits 8..31 publican `saved_cycles` del optimizador), `weight_addr`
  y `weight_len`; a continuación `code_words` palabras de 64 bits y la sección
  `RO_WEIGHTS` (magia de 10 B + `u16` reservado + `u32` longitud + bytes).
- Circuit-Flow: cada caja `[ MNEMÓNICO operandos ]` se traduce a una
  instrucción canónica; los rieles `──►` son separadores visuales y no se
  emiten. Las etiquetas, directivas y comentarios fuera de cajas se conservan.
  Los corchetes de memoria `[SPn, #off]` no se confunden con cajas.
- El optimizador `--opt-level 1` fusiona `sys.mmul`+epílogo en `sys.fused`
  (ahorro 20 ciclos) y agrupa `tload` independientes en ráfaga (ahorro 15
  ciclos por movimiento); solo reordena programas sin control de flujo para
  no alterar desplazamientos de salto.

---

## Hito 3 — Piezas Lego, discovery de topología y verificación lockstep

### D.1 Contrato físico de conectores universales

Toda pieza (`bricks/brick_*.v`) expone el conector universal:

| Señal | Dirección | Descripción |
|---|---|---|
| `clk` | entrada | Reloj físico único |
| `rst_n` | entrada | Reset asíncrono activo-bajo |
| `valid` | entrada | Valida la transacción del bus |
| `ready` | salida | Acepta la transacción |
| `bus_1024b` | entrada/salida | Bus ancho de 128 B |

Las piezas se cablean directamente sin intérpretes ni librerías en RAM:
`brick_decoder_c3.v` (C3 supervisor + C0), `brick_sram_unpack.v` (SRAM 2 MiB,
32 páginas de 64 KiB, unpack combinacional `.i8/.fp8/.i4/.t2/.ci8/.cfp16`),
`brick_systolic_math.v` (`TILE_DIM` hasta 64, `sys.fused`, `sys.mmul`,
`math.cordic`, `math.fft`, `geo.pyth`, `geo.quad`, `bio.align`),
`brick_noc_ring.v` (anillo bidireccional 4×256 bits) y
`brick_qpu_bridge.v` (Rubidio/Fotónica/Criogénica).

### D.2 `BIOS_BRICK_MASK` y discovery único

La máscara de 64 bits publicada por C3 en `telem.rd` con `Rsel = 1` tiene el
siguiente mapa:

| Bits | Campo |
|---|---|
| `[3:0]` | Clústeres activos `C0..C3` |
| `[11:4]` | `TILE_DIM` del motor sistólico (8..64) |
| `[12]` | Motor `CORDIC/GEO` presente |
| `[16:13]` | Tipo de QPU (`0` ninguna, `1` Rubidio, `2` Fotónica, `3` Criogénica) |
| `[48:17]` | Presupuesto `COHERENCE_NS` |

`telem.rd` con `Rsel = 1` completa en **1 ciclo**, escribe la máscara como
primera palabra little-endian del tile de 2048 B (resto a cero) e incrementa
`bios_discovery_reads`. El programa `boot_crystallize_topology.hisa` lee esa
máscara una sola vez, la replica en registros y cristaliza `RO_TOPOLOGY` en
SRAM; después sella la página con `mmu.seal` y cualquier escritura posterior
sobre página sellada dispara `TRAP_MEMORY_FAULT`. No existe reescaneo de
topología tras el arranque. El cortafuegos físico de C3 rechaza intentos de
`mmu.seal` o `clk.gate` no autorizados desde `C0..C2` con
`TRAP_PRIV_VIOLATION`.

### D.3 Ensamblado y exportación

Herramientas de la CLI Rust:

| Comando | Función |
|---|---|
| `holle-cli assemble-chip --bricks c3,c0,systolic,noc_ring,qpu_bridge --bios-mask <hex> -o rtl/holle_assembled_chip.v` | Aplana contrato y piezas en un único RTL cableado y emite el zócalo Gen9 |
| `holle-cli export-hex <archivo.himg> --outdir <dir>` | Genera `code.hex` y `weights.hex` para cargar la SRAM por puerto host |
| `holle-cli trace-ref <archivo.himg> [--profile <archivo.qprf>] [--cluster N] [--bios-mask <hex>] [--inject-anomaly] [--inject-qpu-noise] --max-steps N -o <ref_trace.txt>` | Emite la traza de referencia `R`/`T` paso a paso del modelo Golden Rust |

El ensamblador `#![no_std]` `brick_linker.rs` no requiere asignación dinámica
y produce `rtl/holle_assembled_chip.v` (sin `include` externo) y el
envoltorio standalone `rtl/holle_gen9_socket.v`.

### D.4 Verificación lockstep y síntesis

`tb/tb_holle_lockstep.v` con Icarus Verilog (`-g2012`) compara cada
instrucción retirada (`R`) y cada trap (`T`) campo a campo contra la traza de
Rust: PC, palabra, ciclos, total, trap, 16 registros y 8 punteros de pila.
También comprueba los checkpoints finales de los cinco escenarios:
`boot_crystallize_topology` (máscara `0x140F`, una lectura de discovery,
páginas 1 y 24..31 selladas, `TRAP_MEMORY_FAULT`), `c0_priv_violation`
(`TRAP_PRIV_VIOLATION` en C0), `cluster3_boot_propioception` (anomalía
`T3[0]=7`, página 16 aislada, 9 tramas NoC), `hybrid_qec_circuit_flow`
(6 puertas, 1 medición, síndrome `0x01`, T4 devuelto; perfil tight con
`TRAP_COHERENCE_EXCEEDED` en `qpu.sync`) y `supercalc_bio_geo`
(`T4/T5=(3,4)`, `T6[0]=7`, `T7[0]=5`, `ACC0=25`, bio máx `125`).

La regresión completa se ejecuta con `tb/run_lockstep.sh` (6/6
configuraciones en PASS). En Yosys 0.33, `read_verilog` + `hierarchy -check`
+ `proc` + `opt` + `stat` sobre `rtl/holle_assembled_chip.v` cierra sin
errores ni latches (`$dlatch`/`$adlatch` = 0, memorias = 0), con los macros
físicos `sram_2m`, `brick_systolic_math` y `brick_qpu_bridge` declarados como
`blackbox` para síntesis y simulados conductualmente en Icarus.

---

**Autoría / Copyright:** © 2026 Aggregat 4 - Chile. Distribuido bajo licencia MIT.
