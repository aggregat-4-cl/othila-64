# Hölle-ISA v1.0 — Gramática formal LL(1) de Hölle-ASM

**Depende de:** `01_arquitectura.md` y `02_opcodes_y_bits.md`.
**Propósito:** definir sin ambigüedad el lenguaje fuente ensamblador
`Hölle-ASM` que consume el ensamblador del Kernel Hölle y que produce
instrucciones de 64 bits de Hölle-ISA v1.0.

---

## 1. Convenciones EBNF y flujo léxico

Se usa EBNF extendido:

| Notación | Significado |
|---|---|
| `'texto'` | terminal literal (token) |
| `A B` | concatenación |
| `A \| B` | alternativa |
| `[ A ]` | `A` opcional (cero o una vez) |
| `{ A }` | `A` repetido cero o más veces |
| `ε` | producción vacía |
| `MAYÚSCULAS` | no terminal o token léxico definido en §2 |

El analizador léxico aplica **maximal munch**: en cada posición consume el
lexema más largo que corresponda a un token válido. Se descartan como
separadores:

```text
ESPACIO     ::= [ \t\r\n]+
COMENTARIO  ::= ';' [^\r\n]*          ; hasta fin de línea, no se emite token
```

No hay continuaciones de línea ni comentarios de bloque. El flujo de tokens
termina con el token especial `EOF` (`$`). El lenguaje es **sensible a
mayúsculas/minúsculas**: los mnemónicos, modificadores y directivas se
escriben en minúsculas; los nombres de registro usan exactamente
`R`/`SP`/`T`/`ACC`/`C` en mayúscula.

---

## 2. Categorías léxicas

### 2.1 Tokens de registro (clases cerradas)

```text
RREG    ::= 'R' ( [0-9] | '1' [0-5] )                 ; R0..R15
SPREG   ::= 'SP' [0-7]                                ; SP0..SP7
TREG    ::= 'T' [0-7]                                 ; T0..T7
ACCREG  ::= 'ACC' [0-3]                               ; ACC0..ACC3
CREG    ::= 'C' [0-3]                                 ; C0..C3
```

Cada token de registro lleva su código de 6 bits asociado
(`R_n = 0x00+n`, `SP_n = 0x10+n`, `T_n = 0x18+n`, `ACC_n = 0x20+n`,
`C_n = 0x30+n`). Los nombres `R16`..`R99`, `SP8`.., `T8`.., `ACC4`.., `C4`..
no son válidos y el lexer los rechaza como error léxico (no se reinterpretan
como identificadores).

### 2.2 Literales numéricos e inmediatos

```text
DIGITO      ::= [0-9]
HEXDIGITO   ::= [0-9A-Fa-f]
BINDIGITO   ::= [0-1]

DEC         ::= DIGITO { DIGITO }
HEX         ::= '0x' HEXDIGITO { HEXDIGITO }
BIN         ::= '0b' BINDIGITO { BINDIGITO }
NUM         ::= HEX | BIN | DEC
IMM         ::= '#' NUM                               ; sin espacio tras '#'
HEX64       ::= '0x' HEXDIGITO{64}                    ; exactamente 64 dígitos hex
```

- `NUM` se usa en `.org`; su valor debe caber en 21 bits sin signo
  (`0..0x1FFFFF`).
- `IMM` es un inmediato sin signo de 29 bits (`0..0x1FFFFFFF`); no se admite
  signo `-` ni `+`. Un valor fuera de rango es error de ensamblado.
- `HEX64` es un literal de fila `.i4row`: exactamente 64 dígitos
  hexadecimales que representan 64 elementos `.i4` (32 bytes) en orden de
  columna de izquierda a derecha (ver §5.2). El prefijo `0x` no cuenta como
  dígito.
- El lexer reconoce `HEX64` antes que `NUM` por maximal munch y por la regla
  de longitud exacta.

### 2.3 Identificadores y etiquetas

```text
IDENT       ::= ( [A-Za-z_] ) { [A-Za-z0-9_] }
```

Un `IDENT` no puede ser ninguna palabra reservada: mnemónico, modificador,
directiva, nombre de registro ni `ACC`/`SP`/`R`/`T`/`C` aislados. Las
etiquetas se declaran con `IDENT ':'` y se referencian con `IDENT` en los
operandos de control de flujo. El espacio de nombres de etiquetas es global
en la unidad de ensamblado; una etiqueta no puede definirse dos veces.

### 2.4 Mnemónicos (palabras reservadas)

Cada mnemónico es **un solo token** (`MNEM`), aunque contenga un punto
interno. El lexer reconoce exactamente estos 27 terminales:

```text
; Dominio escalar
'nop'  'mov'  'add'  'sub'  'cmp'  'jmp'  'beq'  'bne'
'ld64' 'st64' 'iret' 'halt'

; Dominio tensorial y memoria
'dma.pref' 'tload' 'tstore' 'sys.mmul' 'sys.fused' 'sys.attn'
'sync.mem' 'sync.sys'

; Dominio sistémico y NoC
'noc.tx' 'noc.rx' 'sync.noc' 'telem.rd' 'krn.act.if' 'mmu.seal' 'clk.gate'
```

Un intento de usar un mnemónico como etiqueta (`add:`) es error sintáctico:
`add` se tokeniza como mnemónico, no como `IDENT`.

### 2.5 Modificadores (palabras reservadas con punto inicial)

```text
DT_FP8    ::= '.fp8'
DT_I8     ::= '.i8'
DT_I4     ::= '.i4'
DT_T2     ::= '.t2'

ACT_RELU  ::= '.relu'
ACT_SILU  ::= '.silu'
ACT_GELU  ::= '.gelu'

NORM_RMS  ::= '.rms'
NORM_LN   ::= '.ln'
```

Los modificadores se tokenizan como unidades completas. En
`sys.fused.i4.relu.rms`, el flujo es:
`'sys.fused'` `DT_I4` `ACT_RELU` `NORM_RMS`.

### 2.6 Directivas, puntuación y fin de archivo

```text
D_ORG      ::= '.org'
D_I4ROW    ::= '.i4row'
COMA       ::= ','
LBRACK     ::= '['
RBRACK     ::= ']'
COLON      ::= ':'
EOF        ::= '$'
```

### 2.7 Reglas de maximal munch relevantes

1. `sys.fused.i4` se divide en `'sys.fused'` y `DT_I4`: `'sys.fused'` es un
   token reservado completo y `.i4` es un modificador.
2. `.org` y `.i4row` son tokens de directiva; no son modificadores.
3. `R1` es `RREG`; `R10` es `RREG` (no `R1` seguido de `0`); `R16` es error
   léxico.
4. `#0x800` es un único token `IMM`; `# 0x800` con espacio intermedio es
   error léxico porque `#` debe ir seguido inmediatamente de `NUM`.
5. `0x` seguido de exactamente 64 dígitos hex es `HEX64`; con otra cantidad
   de dígitos es `NUM`.

---

## 3. Gramática sintáctica LL(1) completa

```ebnf
program        ::= { line } EOF

line           ::= label_def
                 | statement

label_def      ::= IDENT COLON

statement      ::= instr
                 | directive

directive      ::= D_ORG NUM
                 | D_I4ROW HEX64

instr          ::= scalar_instr
                 | tensor_instr
                 | system_instr

; ------------------------------------------------------------
; Dominio escalar
; ------------------------------------------------------------

scalar_instr   ::= 'nop'
                 | 'mov' mov_ops
                 | 'add' RREG COMA RREG COMA alu_src
                 | 'sub' RREG COMA RREG COMA alu_src
                 | 'cmp' RREG COMA alu_src
                 | 'jmp' IDENT
                 | 'beq' IDENT
                 | 'bne' IDENT
                 | 'ld64' RREG COMA mem
                 | 'st64' mem COMA RREG
                 | 'iret'
                 | 'halt'

mov_ops        ::= RREG COMA mov_r_src
                 | SPREG COMA mov_sp_src

mov_r_src      ::= RREG
                 | SPREG
                 | CREG
                 | IMM

mov_sp_src     ::= RREG
                 | SPREG
                 | IMM

alu_src        ::= RREG
                 | IMM

; ------------------------------------------------------------
; Dominio tensorial y memoria
; ------------------------------------------------------------

tensor_instr   ::= 'dma.pref' mem COMA RREG COMA RREG
                 | 'tload' DTYPE TREG COMA mem
                 | 'tstore' DTYPE mem COMA TREG
                 | 'sys.mmul' DTYPE tensor_dst COMA TREG COMA TREG
                 | 'sys.fused' fused_mods TREG COMA TREG COMA TREG
                 | 'sys.attn' DTYPE TREG COMA TREG COMA TREG
                 | 'sync.mem'
                 | 'sync.sys'

tensor_dst     ::= TREG
                 | ACCREG

fused_mods     ::= DTYPE fused_tail_dt
                 | ACTMOD fused_tail_act
                 | NORMMOD fused_tail_norm

fused_tail_dt  ::= ε
                 | ACTMOD [ NORMMOD ]
                 | NORMMOD [ ACTMOD ]

fused_tail_act ::= DTYPE [ NORMMOD ]
                 | NORMMOD DTYPE

fused_tail_norm ::= DTYPE [ ACTMOD ]
                 | ACTMOD DTYPE

DTYPE          ::= DT_FP8 | DT_I8 | DT_I4 | DT_T2
ACTMOD         ::= ACT_RELU | ACT_SILU | ACT_GELU
NORMMOD        ::= NORM_RMS | NORM_LN

; ------------------------------------------------------------
; Dominio sistémico y NoC
; ------------------------------------------------------------

system_instr   ::= 'noc.tx' CREG COMA mem
                 | 'noc.rx' mem COMA CREG
                 | 'sync.noc'
                 | 'telem.rd' mem COMA RREG
                 | 'krn.act.if' TREG COMA RREG COMA IDENT
                 | 'mmu.seal' mem COMA RREG
                 | 'clk.gate' CREG COMA RREG

; ------------------------------------------------------------
; Operando de memoria común: base SP + offset inmediato opcional
; ------------------------------------------------------------

mem            ::= LBRACK SPREG [ COMA IMM ] RBRACK
```

### 3.1 Notas de lectura de la gramática

- `'sys.fused' fused_mods ...` obliga a que el `DTYPE` esté presente
  exactamente una vez y permite como máximo un `ACTMOD` y un `NORMMOD`, en
  cualquier orden. Las producciones `fused_tail_*` enumeran las 11 secuencias
  válidas: `dtype`; `dtype act`; `act dtype`; `dtype norm`; `norm dtype`;
  `dtype act norm`; `dtype norm act`; `act dtype norm`; `norm dtype act`;
  `act norm dtype`; `norm act dtype`.
- `tload`, `tstore`, `sys.mmul` y `sys.attn` exigen exactamente un `DTYPE`
  inmediatamente después del mnemónico y no aceptan `ACTMOD` ni `NORMMOD`.
- `mov` con destino `SPREG` no acepta `CREG` como fuente; el resto de
  combinaciones de registro y el inmediato se ajustan a `mov_r_src` y
  `mov_sp_src`.
- El offset de `mem` es opcional y, si se omite, el ensamblador codifica
  `IMM_OFFSET = 0`. La forma canónica completa es `[SPx, #off]`; la forma
  abreviada `[SPx]` está permitida por la gramática.
- La coma es obligatoria entre operandos; no se admiten espacios como
  separadores de operandos ni paréntesis.

---

## 4. Demostración de la propiedad LL(1)

Un conjunto de producciones es LL(1) si para cada no terminal `A` con
alternativas `α` y `β` se cumple
`FIRST(α) ∩ FIRST(β) = ∅` y, si `α` es anulable, `FIRST(β) ∩ FOLLOW(A) = ∅`.

### 4.1 `FIRST` de los no terminales

| No terminal | `FIRST` |
|---|---|
| `program` | `STMT_START ∪ {IDENT}` |
| `line` | `STMT_START ∪ {IDENT}` |
| `label_def` | `{IDENT}` |
| `statement` | `STMT_START` |
| `directive` | `{D_ORG, D_I4ROW}` |
| `instr` | `{27 mnemónicos}` |
| `scalar_instr` | `{'nop','mov','add','sub','cmp','jmp','beq','bne','ld64','st64','iret','halt'}` |
| `tensor_instr` | `{'dma.pref','tload','tstore','sys.mmul','sys.fused','sys.attn','sync.mem','sync.sys'}` |
| `system_instr` | `{'noc.tx','noc.rx','sync.noc','telem.rd','krn.act.if','mmu.seal','clk.gate'}` |
| `mov_ops` | `{RREG, SPREG}` |
| `mov_r_src` | `{RREG, SPREG, CREG, IMM}` |
| `mov_sp_src` | `{RREG, SPREG, IMM}` |
| `alu_src` | `{RREG, IMM}` |
| `mem` | `{LBRACK}` |
| `tensor_dst` | `{TREG, ACCREG}` |
| `fused_mods` | `{DTYPE, ACTMOD, NORMMOD}` |
| `fused_tail_dt` | `{ACTMOD, NORMMOD, ε}` |
| `fused_tail_act` | `{DTYPE, NORMMOD}` |
| `fused_tail_norm` | `{DTYPE, ACTMOD}` |
| `DTYPE` | `{DT_FP8, DT_I8, DT_I4, DT_T2}` |
| `ACTMOD` | `{ACT_RELU, ACT_SILU, ACT_GELU}` |
| `NORMMOD` | `{NORM_RMS, NORM_LN}` |

Donde:

```text
STMT_START = {27 mnemónicos} ∪ {D_ORG, D_I4ROW}
           = {'nop','mov','add',...,'clk.gate','.org','.i4row'}
```

### 4.2 `FOLLOW` de los no terminales

| No terminal | `FOLLOW` |
|---|---|
| `program` | `{EOF}` |
| `line`, `label_def`, `statement`, `instr`, `scalar_instr`, `tensor_instr`, `system_instr`, `directive` | `{EOF} ∪ STMT_START ∪ {IDENT}` |
| `mov_ops`, `mov_r_src`, `mov_sp_src`, `alu_src` | `FOLLOW(instr)` |
| `mem` | `{COMA} ∪ FOLLOW(instr)` |
| `tensor_dst` | `{COMA}` |
| `fused_mods` | `{TREG}` |
| `fused_tail_dt` | `{TREG}` |
| `fused_tail_act` | `{TREG}` |
| `fused_tail_norm` | `{TREG}` |
| `DTYPE` | `{TREG, LBRACK, ACCREG, ACTMOD, NORMMOD}` |
| `ACTMOD` | `{TREG, NORMMOD, DTYPE}` |
| `NORMMOD` | `{TREG, ACTMOD, DTYPE}` |

### 4.3 Verificación de disjunción

1. **`line`:** `FIRST(label_def) = {IDENT}` y
   `FIRST(statement) = STMT_START`; son disjuntos porque ningún mnemónico ni
   directiva es un `IDENT`.
2. **`statement`:** `directive` empieza por `D_ORG`/`D_I4ROW`; `instr` empieza
   por uno de los 27 mnemónicos. Disjuntos.
3. **`instr`:** los tres dominios tienen conjuntos de mnemónicos disjuntos
   (12 + 8 + 7 = 27).
4. **Dentro de cada dominio:** cada alternativa comienza con un mnemónico
   distinto; no hay prefijos compartidos a nivel de token porque cada
   mnemónico es un único token.
5. **`mov_ops`:** `{RREG}` frente a `{SPREG}`; disjuntos.
6. **`mov_r_src` / `mov_sp_src` / `alu_src` / `tensor_dst`:** clases de token
   disjuntas (`RREG`, `SPREG`, `CREG`, `IMM`, `TREG`, `ACCREG`).
7. **`mem`:** `LBRACK` es el único primer token. Tras `SPREG`, el siguiente
   token es `COMA` (offset presente) o `RBRACK` (offset ausente); ambos son
   disjuntos. `RBRACK` es el `FOLLOW` del bloque opcional `[COMA IMM]`, y
   `COMA` pertenece a `FIRST` de ese bloque y también a `FOLLOW(mem)` cuando
   `mem` va seguido de otro operando.
8. **`fused_mods`:** las tres alternativas empiezan con `DTYPE`, `ACTMOD` o
   `NORMMOD`, conjuntos disjuntos.
9. **`fused_tail_dt`:** alternativas con `FIRST = {ACTMOD}`, `{NORMMOD}` y
   `ε`. Como `ε` es anulable, se comprueba
   `{ACTMOD,NORMMOD} ∩ FOLLOW(fused_tail_dt) = {ACTMOD,NORMMOD} ∩ {TREG} = ∅`.
   En `ACTMOD [NORMMOD]`, el opcional `NORMMOD` tiene
   `FIRST={NORMMOD}` y `FOLLOW(fused_tail_dt)={TREG}`; disjuntos.
10. **`fused_tail_act`:** `DTYPE [...]` frente a `NORMMOD DTYPE`; primeros
    disjuntos `{DTYPE}` vs `{NORMMOD}`. El opcional `[NORMMOD]` tiene
    `FIRST={NORMMOD}` y `FOLLOW={TREG}`; disjunto.
11. **`fused_tail_norm`:** análogo con `{DTYPE}` vs `{ACTMOD}` y opcional
    `[ACTMOD]`.
12. **`directive`:** `D_ORG` vs `D_I4ROW`; disjuntos.

El analizador descendente recursivo necesita como máximo **1 token de
lookahead** en todas las decisiones. No existen producciones izquierdo-recursivas
ni ambigüedades.

---

## 5. Semántica estática y reglas de ortogonalidad

### 5.1 Ortogonalidad de operandos

1. **Prohibido memoria-a-memoria.** Ninguna instrucción admite dos operandos
   `mem`. Las operaciones que combinan SRAM con otro estado son siempre
   `SRAM ↔ registro` (`ld64`/`st64`), `SRAM ↔ tensor` (`tload`/`tstore`) o
   `SRAM ↔ interfaz` (`dma.pref`, `noc.tx`, `noc.rx`, `telem.rd`). No existe
   `mov [SPa, #x], [SPb, #y]`, ni ALU con destino en memoria, ni
   read-modify-write.
2. **Un solo destino.** Toda instrucción escribe como máximo un destino
   arquitectónico (`DST`) o, en transferencias a memoria, la región de SRAM
   indicada por `DST` como base. `tstore`, `st64`, `dma.pref`, `noc.tx`,
   `noc.rx`, `telem.rd` y `mmu.seal` usan `DST` como base `SP` porque el
   destino lógico es memoria/página, no un registro.
3. **Orden estricto `MNEMONIC[.MODS] DST, SRC1, SRC2`.** Los operandos se
   escriben siempre en el orden de sus roles:
   - destino primero (`DST`), después primera fuente (`SRC1`), después segunda
     fuente (`SRC2`);
   - si una instrucción carece de alguno de esos roles, se omiten los roles
     ausentes **sin reordenar** los presentes (`cmp` tiene solo `SRC1,SRC2`;
     `st64`/`tstore`/`noc.rx`/`telem.rd`/`mmu.seal` tienen `DST=memoria,
     SRC1=fuente`; `dma.pref` tiene `DST=memoria, SRC1=Rglobal, SRC2=Rlen`);
   - los modificadores van inmediatamente después del mnemónico, antes de
     cualquier operando, y nunca después de una coma;
   - no se admite conmutar operandos: el ensamblador no reordena `sub`,
     `cmp`, `sys.mmul`, `sys.fused`, `sys.attn`, `krn.act.if` ni `mmu.seal`;
     `sys.mmul`/`sys.fused` calculan `SRC1 · SRC2` (filas de `SRC1` por
     columnas de `SRC2`), no `SRC2 · SRC1`.
4. **Sin direccionamiento implícito de memoria.** La única forma de memoria
   es `mem ::= '[' SPREG [ ',' IMM ] ']'`. No hay `[Rn]`, ni base+índice, ni
   post-incremento, ni PC-relativo para datos. `R` nunca es dirección; `SP`
   nunca es dato escalar salvo en `mov`.
5. **Sin banderas implícitas.** Solo `cmp` escribe `ZF`; `add` y `sub` no
   actualizan banderas. `jmp`, `beq`, `bne` no modifican registros.
6. **Sin efectos laterales ocultos.** Cada instrucción tiene los efectos
   declarados en `02_opcodes_y_bits.md` §5; los traps son precisos. Las
   únicas operaciones asíncronas son `dma.pref` y `noc.tx`, ordenadas por
   `sync.mem` y `sync.noc`.

### 5.2 Directivas y imagen de memoria

| Directiva | Sintaxis | Efecto |
|---|---|---|
| `.org` | `.org NUM` | Fija el contador de ubicación absoluto en `NUM` (bytes, `0..0x1FFFFF`). No emite bytes. |
| `.i4row` | `.i4row HEX64` | Emite 32 bytes: 64 elementos `.i4` de una fila de 64 columnas y avanza el contador 32 bytes. |

- `.org` puede aparecer antes de instrucciones o datos y puede desplazar el
  contador hacia adelante o hacia atrás, siempre que no se solapen dos
  emisiones. El ensamblador construye una imagen dispersa de la SRAM local;
  las zonas no emitidas no se inicializan arquitectónicamente (el cargador
  de arranque las deja a cero).
- Una instrucción solo puede emitirse en una dirección múltiplo de 8. Un
  `.i4row` solo puede emitirse en una dirección múltiplo de 32; para un tile
  `.i4` completo, la base debe ser múltiplo de 256 y deben emitirse 64 filas
  contiguas.
- `HEX64` se interpreta de izquierda a derecha como los elementos de columna
  `j = 0..63`. El par de dígitos `(2m, 2m+1)` forma el byte `m` con el
  elemento `2m` en el nibble bajo y `2m+1` en el nibble alto. Ejemplo:
  `0xA1F0...` coloca `0x1` en la columna 0 (nibble bajo de `0xA1`), `0xA` en
  la columna 1 (nibble alto), `0x0` en la columna 2 y `0xF` en la columna 3.
  Cada dígito hex es un valor `.i4` en complemento a dos (`0..7` positivos,
  `8..F` negativos).
- Las etiquetas se resuelven a su dirección de byte absoluta. En `jmp`,
  `beq`, `bne` y `krn.act.if`, el ensamblador codifica
  `IMM_OFFSET = (dirección_etiqueta − (dirección_instrucción + 8)) / 8`, que
  debe ser entero y caber en `S29`. Se permiten referencias hacia adelante.
- Un archivo debe contener al menos una instrucción o directiva; `program`
  vacío es válido sintácticamente pero el cargador de arranque lo rechaza por
  no tener vector de reset.

### 5.3 Comprobaciones semánticas obligatorias del ensamblador

1. Rangos: `IMM ∈ [0, 0x1FFFFFFF]`; `NUM` de `.org ∈ [0, 0x1FFFFF]`;
   `S29` para saltos; `HEX64` con exactamente 64 dígitos hex.
2. Alineamiento de emisión: instrucciones en múltiplos de 8; `.i4row` en
   múltiplos de 32; sin solapamiento de rangos emitidos.
3. Etiquetas: definición única, referencia definida, destino de salto dentro
   de `[0, 0x1FFFFF]`, alineado a 8 y con desplazamiento representable en
   `S29`.
4. Modificadores: ya están restringidos por la gramática; el ensamblador
   verifica además que `DTYPE`, `ACTMOD` y `NORMMOD` tengan los códigos de
   `02_opcodes_y_bits.md` §3.
5. Registros: las clases ya están restringidas por la gramática; el
   ensamblador emite el código de 6 bits de §4 de `02_opcodes_y_bits.md`.
6. Las formas `[SPx]` sin offset equivalen a `[SPx, #0]`.
7. Las instrucciones con `imm` usan `SRC2=0x3F`; las formas con registro usan
   `SRC2=0` e `IMM_OFFSET=0` (salvo las instrucciones cuyo segundo operando
   es registro y no llevan inmediato).

### 5.4 Ejemplo de derivación

Para la línea:

```text
sys.fused.i4.relu.rms T3, T1, T0
```

la derivación es:

```text
statement → instr → tensor_instr
  → 'sys.fused' fused_mods TREG ',' TREG ',' TREG
  → 'sys.fused' (DTYPE fused_tail_dt) TREG ',' TREG ',' TREG
  → 'sys.fused' (DT_I4 (ACTMOD [NORMMOD])) TREG ',' TREG ',' TREG
  → 'sys.fused' DT_I4 ACT_RELU NORM_RMS TREG ',' TREG ',' TREG
  → 'sys.fused' DT_I4 ACT_RELU NORM_RMS T3 ',' T1 ',' T0
```

La codificación resultante es la de `02_opcodes_y_bits.md` §7.1:
`0x50C4_B6CB_0000_0000`.

---

## 6. Extensiones gramaticales del Hito 2

Se conservan intactas todas las producciones del Hito 1; las novedades son
aditivas:

```ebnf
DTYPE          ::= 'fp8' | 'i8' | 'i4' | 't2' | 'ci8' | 'cfp16'
QREG           ::= 'Q0' | ... | 'Q7'
QNODE          ::= 'C_QPU'
GATE           ::= 'rx' | 'ry' | 'rz' | 'h' | 'cnot' | 'cz' | 'phase'

qpu_topo       ::= 'qpu.topo' mem ',' RREG
qpu_gate       ::= 'qpu.gate.' GATE ( QREG [ ',' QREG ] [ ',' IMM ] )?
qpu_meas       ::= 'qpu.meas' TREG ',' RREG
qpu_sync       ::= 'qpu.sync'

math_fft       ::= 'math.fft' [ '.' ( 'ci8' | 'cfp16' ) ] TREG ',' TREG
math_cordic    ::= 'math.cordic' { '.' ( 'circ' | 'hyp' | 'ci8' | 'cfp16' ) } TREG ',' TREG ',' RREG
math_pde       ::= 'math.pde' { '.' ( 'lap' | 'grad' | DTYPE ) } TREG ',' mem
qpu_contract   ::= 'qpu.contract' [ '.' ( 'ci8' | 'cfp16' ) ] TREG ',' TREG ',' TREG
bio_align      ::= 'bio.align' [ '.' 'i8' ] TREG ',' TREG ',' TREG
bio_stoch      ::= 'bio.stoch' [ '.' DTYPE ] TREG ',' TREG ',' RREG
geo_pyth       ::= 'geo.pyth' { '.' ( 'norm' | 'dist' | 'hyp' ) } TREG ',' TREG [ ',' TREG ]
geo_vec        ::= 'geo.vec.' ( 'cross' | 'wedge' | 'quat' | 'bloch' ) TREG ',' TREG [ ',' TREG ]
geo_quad       ::= 'geo.quad' ACCREG ',' TREG ',' TREG
geo_proj       ::= 'geo.proj.' ( 'ortho' | 'stereo' ) TREG ',' TREG [ ',' TREG ]

circuit_flow   ::= box ( rail box )*
box            ::= '[' mnemonic [ operand { ',' operand } ] ']'
rail           ::= { '─' | '►' }        (* separador visual; no se ensambla *)
```

- El preprocesador Circuit-Flow convierte cada `box` en una instrucción
  canónica, conserva el prefijo de etiqueta `etiqueta:` y trata como memoria
  cualquier corchete que comience por `SPn` (`[SPn, #off]`), por lo que no se
  confunde con una caja.
- Los ficheros `.qprf` no son ensamblables: son perfiles de sustrato
  `clave=valor`, con `#` como comentario de línea, y se validan con
  `qprofile::QProfile::from_str`.
- Los códigos lógicos `0x40`..`0x49` del bloque de supercálculo se materializan
  en `0x34`..`0x3D` por el límite de 6 bits de `OPCODE` (ver
  `02_opcodes_y_bits.md`, Apéndice C).

---

**Autoría / Copyright:** © 2026 Aggregat 4 - Chile. Distribuido bajo licencia MIT.
