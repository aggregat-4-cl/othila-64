# Hölle-ISA v1.0 — Modelo abstracto de máquina (`silicon_gen9`)

**Estado:** especificación normativa del Hito 1.
**Ámbito:** arquitectura visible al programador, modelo de memoria, estado
arquitectónico, privilegios y modelo de ejecución de `silicon_gen9` con el
Kernel Hölle.

---

## 1. Principios de diseño

Hölle-ISA v1.0 es una ISA de máquina **híbrida de 64 bits** con tres dominios
ortogonales en un único espacio de instrucciones de longitud fija:

1. **Escalar:** control de flujo, aritmética entera de 64 bits, carga/almacén y
   manejo de punteros locales.
2. **Tensorial y memoria:** transferencia determinista entre SRAM, registros
   tensoriales y acumuladores; productos matriciales 64×64 con epílogos
   fusionados y atención.
3. **Sistémico y NoC:** comunicación entre clústeres, telemetría, disparo
   condicional desde resultados tensoriales, sellado/aislamiento de páginas en
   la MMU y control de reloj.

La ISA no depende de un sistema operativo convencional para ejecutar una
inferencia ni para reaccionar a una anomalía. El Clúster 3 es el ancla de
confianza: ejecuta la propiocepción, sella páginas inmutables y aísla páginas
comprometidas sin delegar en capas superiores.

### 1.1 Convenciones normativas

- `MUST` / **DEBE**: requisito obligatorio de la arquitectura.
- `MUST NOT` / **NO DEBE**: prohibición arquitectónica.
- Una dirección de SRAM es un **byte**; los datos multibyte son
  **little-endian**.
- La unidad de instrucción es de **8 bytes (64 bits)**. El `PC` avanza de 8 en
  8 bytes.
- Todos los campos no usados por una instrucción **DEBEN** codificarse como
  cero, salvo el centinela `0x3F` definido en `02_opcodes_y_bits.md`.
- Cualquier instrucción que viole una restricción de codificación, tipo o
  alineamiento es **precisa**: no modifica registro, SRAM ni estado MMU antes
  de generar su trap.

---

## 2. Topología abstracta de `silicon_gen9`

`silicon_gen9` integra 8 núcleos organizados en 4 clústeres asimétricos de 2
núcleos cada uno. La numeración lógica de núcleos es `core_id = 2*cluster_id +
core_slot`, con `cluster_id ∈ {0,1,2,3}` y `core_slot ∈ {0,1}`.

| Clúster | Núcleos lógicos | Rol arquitectónico | SRAM local | Acceso a MMU mutable |
|---|---|---|---|---|
| `C0` | 0, 1 | Cómputo / ejecución | 2 MiB (0x0020_0000 B) | No |
| `C1` | 2, 3 | Cómputo / ejecución | 2 MiB | No |
| `C2` | 4, 5 | Cómputo / ejecución | 2 MiB | No |
| `C3` | 6, 7 | Supervisión, seguridad, MMU y propiocepción | 2 MiB | **Sí, exclusivamente** |

### 2.1 Recursos por clúster

- **Scratchpad SRAM determinista:** 2 MiB por clúster, direccionable byte a
  byte en `[0x000000, 0x1FFFFF]`. No existe caché tradicional, coherencia
  implícita ni memoria compartida entre clústeres.
- **Arreglo sistólico 64×64:** un multiplicador-acumulador matricial por
  clúster de cómputo y uno en `C3` para el micro-modelo de propiocepción. Cada
  pasada calcula un producto `64×64` por `64×64` con acumulación de 32 bits.
- **Bus NoC de 1024 bits:** enlace punto a punto entre clústeres. Cada
  transacción transporta una trama de **128 bytes** (1024 bits) desde/hacia la
  SRAM local.
- **Controlador de telemetría propioceptiva:** presente en `C3`; captura
  ventanas de 4096 muestras residuales con cuantización `.i4` (ver §5.4).
- **MMU local de 32 páginas:** páginas de 64 KiB; solo `C3` puede modificar el
  estado de una página a `SEALED` o `ISOLATED` (ver §6).

### 2.2 Aislamiento entre clústeres

Un núcleo **NO DEBE** acceder directamente a la SRAM de otro clúster. La única
vía de intercambio es:

1. `noc.tx` desde el clúster origen hacia un clúster destino (`C0`..`C3`);
2. `noc.rx` en el clúster destino;
3. sincronización explícita mediante `sync.noc`.

Las páginas `ISOLATED` de un clúster quedan fuera de toda ruta de lectura,
escritura, ejecución, DMA y NoC de ese clúster.

---

## 3. Modelo de memoria

### 3.1 Espacio de direcciones local

Cada clúster posee un espacio físico local plano de 21 bits útiles:

```text
SRAM_BASE   = 0x00000000
SRAM_LIMIT  = 0x00200000      ; dirección exclusiva (2 MiB)
SRAM_MASK   = 0x001FFFFF
PAGE_SIZE   = 0x00010000      ; 64 KiB
PAGE_COUNT  = 32              ; páginas 0..31
```

Los registros `SP0`..`SP7` son de 32 bits, pero la arquitectura impone el
invariante:

```text
SP[31:21] == 0        y       0 <= SP <= 0x001FFFFF
```

La parte alta no es una extensión de dirección: es un campo que **DEBE** ser
cero. Cualquier escritura en un `SPx` que deje `SPx[31:21] != 0` genera
`TRAP_SRAM_BOUNDS`. Las direcciones efectivas de memoria se calculan siempre
como suma sin signo de 32 bits:

```text
EA = zero_extend_32(SPbase) + zero_extend_29(IMM_OFFSET)
```

y se exige `EA + access_size <= SRAM_LIMIT`; si no, `TRAP_SRAM_BOUNDS`.

### 3.2 Mapa de referencia de `C3` para el arranque

| Rango local | Tamaño | Uso normativo |
|---|---:|---|
| `0x00000000`–`0x000007FF` | 2 KiB | Tile de telemetría `.i4` (64×64) en `SP0`; `SP0 = 0x00000000` |
| `0x00000800`–`0x0000087F` | 128 B | Trama de alerta NoC de `C3` (16 palabras de 64 bits) |
| `0x00010000`–`0x0001FFFF` | 64 KiB | Página 1: pesos `.i4` del micro-modelo; `SP1 = 0x00010000` |
| `0x00100000`–`0x0010FFFF` | 64 KiB | Página 16: ventana de aislamiento; `SP2 = 0x00100000` |
| `0x00180000`–`0x001FEFFF` | 508 KiB | Código de arranque de `C3`; vector de reset `0x00180000` |
| `0x001FF000`–`0x001FFFFF` | 4 KiB | Vector de traps `0x001FF000` (firmware supervisor) |

Las páginas 24..31 (es decir, `0x00180000`–`0x001FFFFF`) nacen en estado
`SEALED` tras el reset: son de solo lectura y ejecución. Las páginas 0..23
nacen `OPEN`. La página 1 se sella en tiempo de ejecución con `mmu.seal`; la
página 16 se aísla con `mmu.seal` cuando el micro-modelo dispara una anomalía.

### 3.3 Alineamientos obligatorios

| Operación | Alineamiento de dirección efectiva | Tamaño tocado |
|---|---:|---:|
| `ld64`, `st64` | 8 bytes | 8 bytes |
| `dma.pref` | 64 bytes | `Rlen` bytes (múltiplo de 64) |
| `noc.tx`, `noc.rx` | 128 bytes | 128 bytes |
| `telem.rd` | 256 bytes | 2048 bytes (tile `.i4`) |
| `tload`, `tstore` `.i8`/`.fp8` | 256 bytes | 4096 bytes |
| `tload`, `tstore` `.i4` | 256 bytes | 2048 bytes |
| `tload`, `tstore` `.t2` | 256 bytes | 1024 bytes |
| `mmu.seal` | 64 KiB (página) | 64 KiB lógica |

Una violación de alineamiento genera `TRAP_ALIGNMENT`. Una operación cuyo
rango `[EA, EA+size)` cruce el límite de una página no es atómica respecto de
la MMU: la MMU comprueba **todos** los bytes del rango antes de ejecutar; si
cualquiera cae en página `ISOLATED` o se intenta escribir en `SEALED`, se
genera `TRAP_MMU_FAULT`.

### 3.4 Sin caché y sin reordenación observable

La SRAM es el único nivel de datos local. Las cargas y almacenes escalares, las
transferencias tensoriales y la DMA observan un orden programado:

- `st64`, `st64` al mismo byte se ejecutan en orden de programa;
- `tload`/`tstore` observan todos los `st64` anteriores alineados al mismo
  rango y ninguna operación posterior observa un `tstore` antes de que éste
  complete;
- `dma.pref` y `noc.tx` son asíncronos respecto del flujo escalar y se
  ordenan con `sync.mem` y `sync.noc`, respectivamente;
- `sync.mem` es una barrera local de memoria: al retirarse, todas las
  escrituras locales anteriores (incluidas DMA, `telem.rd` y `tstore`) son
  visibles para cualquier instrucción posterior del mismo núcleo/clúster.

---

## 4. Estado arquitectónico

### 4.1 Registros escalares `R0`..`R15`

| Propiedad | Valor |
|---|---|
| Cantidad | 16 |
| Ancho | 64 bits |
| Codificación en campo de registro | `0x00`..`0x0F` |
| Reset | `0x0000000000000000` |
| Uso | propósito general y control de flujo del kernel |

Todos son de lectura/escritura. La arquitectura no reserva ninguno como cero
fijo: `R0` es un registro ordinario. Las convenciones de uso (por ejemplo,
registros de argumentos o de retorno) pertenecen al ABI del Kernel Hölle, no a
la ISA. Las operaciones `add` y `sub` son de 64 bits con envoltura módulo
`2^64`; no modifican banderas. Solo `cmp` modifica la bandera `ZF`.

### 4.2 Registros de puntero SRAM `SP0`..`SP7`

| Propiedad | Valor |
|---|---|
| Cantidad | 8 |
| Ancho | 32 bits |
| Codificación en campo de registro | `0x10`..`0x17` |
| Reset | `0x00000000` |
| Invariante | `SPx[31:21] == 0` |

`SPx` contiene una dirección base plana dentro de la SRAM local del clúster.
No puede apuntar a SRAM remota ni a memoria global. Las únicas instrucciones
que escriben `SPx` son `mov` (desde `R`, `SP` o inmediato de 29 bits) y el
mecanismo de carga de contexto del kernel; `add`/`sub` no aceptan `SP` como
destino. Un valor fuera de `[0, 0x1FFFFF]` genera `TRAP_SRAM_BOUNDS`.

### 4.3 Registros tensoriales `T0`..`T7`

| Propiedad | Valor |
|---|---|
| Cantidad | 8 |
| Forma lógica | matriz `64 × 64` (4096 elementos) |
| Codificación en campo de registro | `0x18`..`0x1F` |
| Etiqueta de tipo (`tag`) | `NONE`, `.fp8`, `.i8`, `.i4`, `.t2` |
| Reset | datos a cero, `tag = NONE` |

Cada `Tn` almacena una matriz de 64 filas por 64 columnas y conserva la
etiqueta del último tipo con el que fue escrito. El almacenamiento físico
interno es opaco; la semántica arquitectónica es la del conjunto exacto de
valores de su tipo:

- `.fp8`: `E4M3FN` (1 signo, 4 exponente con sesgo 7, 3 mantisa; sin
  infinitos; máximo `±448`, mínimo subnormal `2^-9`; las codificaciones
  `0x7F` y `0xFF` son NaN reservado y **NO DEBEN** cargarse);
- `.i8`: entero con signo en complemento a dos de 8 bits (`-128..127`);
- `.i4`: entero con signo en complemento a dos de 4 bits (`-8..7`),
  empaquetado denso;
- `.t2`: ternario `{-1, 0, +1}` codificado en 2 bits (`00=0`, `01=+1`,
  `11=-1`; `10` reservado).

Usar un `Tn` con `tag = NONE`, o con `tag` distinto del `DTYPE` exigido por la
instrucción, genera `TRAP_ILLEGAL_DATA`. El empaquetado exacto en SRAM se
define en `02_opcodes_y_bits.md` §6.

### 4.4 Registros acumuladores `ACC0`..`ACC3`

| Propiedad | Valor |
|---|---|
| Cantidad | 4 |
| Forma | matriz `64 × 64` |
| Ancho por elemento | 32 bits |
| Codificación en campo de registro | `0x20`..`0x23` |
| Reset | cero; modo `INT32` |

Cada acumulador tiene un modo dependiente del `DTYPE` de la operación que lo
escribe:

- **Modo `INT32`** para `.i8`, `.i4` y `.t2`: cada elemento es un entero
  con signo de 32 bits en complemento a dos. La suma de 64 productos cabe
  siempre sin desbordamiento:
  - `.i8`: `|Σ| <= 64 · 128 · 128 = 1 048 576 < 2^31`;
  - `.i4`: `|Σ| <= 64 · 8 · 8 = 4096 < 2^31`;
  - `.t2`: `|Σ| <= 64 < 2^31`.
- **Modo `FP32`** para `.fp8`: cada elemento es un `binary32` IEEE-754
  (1 signo, 8 exponente, 23 fracción, sin excepciones). El producto de dos
  valores `E4M3FN` es exacto en `binary32`; la suma se realiza en el orden
  fijo `k = 0,1,...,63` con redondeo al más cercano, empates a par. El máximo
  absoluto posible es `64 · 448² = 12 845 056`, muy por debajo del máximo
  finito de `binary32`; por tanto tampoco hay desbordamiento.

`ACC0` es el acumulador de trabajo de `sys.mmul` (cuando el destino es un
tensor) y de `sys.fused`. `ACC1` es el acumulador de puntuaciones de
`sys.attn`. `ACC0`..`ACC3` pueden ser destino explícito de `sys.mmul`, lo que
permite conservar productos crudos para etapas posteriores o para
diagnóstico. El modo queda determinado por el `DTYPE` de la última escritura.

### 4.5 Identificadores de clúster `C0`..`C3`

| Propiedad | Valor |
|---|---|
| Cantidad | 4 |
| Codificación en campo de registro | `0x30`..`0x33` |
| Valor lógico | `C0 = 0`, `C1 = 1`, `C2 = 2`, `C3 = 3` |
| Reset / mutabilidad | constantes de solo lectura |

`Cx` no es un registro de propósito general: es un identificador simbólico de
clúster. Se usa como operando de `noc.tx`, `noc.rx`, `clk.gate` y como fuente
en `mov Rd, Cx` (que deposita el valor `x` extendido a cero en 64 bits).
`Cx` nunca puede ser destino. El identificador del clúster que ejecuta se
denomina `CLUSTER_ID` en la descripción de privilegios.

### 4.6 Espacio de códigos de registro de 6 bits

| Código | Registro | Código | Registro |
|---:|---|---:|---|
| `0x00`..`0x0F` | `R0`..`R15` | `0x20`..`0x23` | `ACC0`..`ACC3` |
| `0x10`..`0x17` | `SP0`..`SP7` | `0x24`..`0x2F` | reservado |
| `0x18`..`0x1F` | `T0`..`T7` | `0x30`..`0x33` | `C0`..`C3` |
| `0x3F` | centinela `IMM` | `0x34`..`0x3E` | reservado |

El código `0x3F` **NO** identifica un registro: en los campos `SRC` donde se
admite inmediato, indica que el operando es el campo `IMM_OFFSET`. Un código
reservado en un campo de registro genera `TRAP_ILLEGAL_ENCODING`.

### 4.7 Otro estado arquitectónico

| Estado | Ancho | Visibilidad | Descripción |
|---|---:|---|---|
| `PC` | 64 bits (bits útiles 20:0) | programador | Dirección de la próxima instrucción; alineada a 8; bits `[63:21] = 0` |
| `ZF` | 1 bit | programador | Bandera de igualdad actualizada solo por `cmp` |
| `EPC` | 64 bits | supervisor | `PC+8` de la instrucción que causó el trap |
| `CAUSE` | 8 bits | supervisor | Código de trap (`0x00`..`0x0F`) |
| `TRAP_DEPTH` | 2 bits | supervisor | 0 en modo normal; 1 dentro del vector de traps |
| `PAGE_STATE[0..31]` | 2 bits c/u | supervisor | `OPEN`, `SEALED`, `ISOLATED` por página local |

`PAGE_STATE` es estado arquitectónico de la MMU local. `EPC`, `CAUSE`,
`TRAP_DEPTH` y `PAGE_STATE` no se codifican en los campos de registro de 6
bits; solo el Clúster 3 puede modificarlos, y `PAGE_STATE` únicamente mediante
`mmu.seal`.

---

## 5. Modelo de ejecución

### 5.1 Ciclo de instrucción

1. **Fetch:** leer 8 bytes en `PC` de la SRAM local. La página debe estar
   `OPEN` o `SEALED` (ejecución permitida); `ISOLATED` produce
   `TRAP_MMU_FAULT`.
2. **Decode:** validar OPCODE, dominios reservados, campos de registro,
   `DTYPE`, `ACT`, `NORM` y modificadores.
3. **Execute:** leer operandos, comprobar alineamiento, límites, permisos de
   página y privilegios.
4. **Writeback / commit:** escribir como máximo un destino arquitectónico y
   avanzar `PC` a `PC+8` (o al destino de un salto tomado).

No hay ranuras de demora: una instrucción de salto tomada actualiza `PC` de
forma inmediata. Las instrucciones son secuenciales en un núcleo; los dos
núcleos de un clúster comparten SRAM local pero **no** comparten registros,
`PC`, `ZF` ni estado de pipeline. La coherencia entre núcleos del mismo
clúster se obtiene con `sync.mem` o mediante el protocolo del kernel; la ISA
no garantiza atomicidad entre núcleos más allá de las operaciones de 64 bits
alineadas (`ld64`/`st64`) y las transferencias DMA/tensoriales, que son
atómicas respecto de la MMU y de la reserva de SRAM.

### 5.2 Condición de salto

`cmp A, B` calcula `A - B` sin escribir resultado y fija:

```text
ZF = 1  si  A == B (comparación de 64 bits)
ZF = 0  en caso contrario
```

`beq` toma el salto si `ZF = 1`; `bne` lo toma si `ZF = 0`. `jmp` es
incondicional. El destino efectivo de los tres es:

```text
target = PC + 8 + sign_extend_29(IMM_OFFSET) · 8
```

`krn.act.if` usa la misma fórmula para su rama condicional. La dirección
`target` debe ser múltiplo de 8 y pertenecer a una página ejecutable; si no,
`TRAP_SRAM_BOUNDS` o `TRAP_MMU_FAULT` antes de actualizar `PC`.

### 5.3 Traps

| Código | Nombre | Causa |
|---:|---|---|
| `0x00` | `TRAP_ILLEGAL_ENCODING` | OPCODE reservado, `DTYPE`/`ACT`/`NORM` reservado o modificador no permitido |
| `0x01` | `TRAP_PRIV_VIOLATION` | `mmu.seal` con `CLUSTER_ID != 3`, o `clk.gate` no autorizado |
| `0x02` | `TRAP_ILLEGAL_DATA` | `T` con `tag=NONE` o `tag` incompatible, código `.t2=10`, `.fp8` NaN reservado, política MMU inválida |
| `0x03` | `TRAP_SRAM_BOUNDS` | `SP` fuera de rango, dirección efectiva fuera de SRAM o destino de salto inválido |
| `0x04` | `TRAP_ALIGNMENT` | Dirección efectiva no alineada según §3.3 |
| `0x05` | `TRAP_MMU_FAULT` | Escritura en `SEALED`, acceso a `ISOLATED`, o fetch no ejecutable |
| `0x06`..`0x0F` | reservados | No generados por Hölle-ISA v1.0 |

Al producirse un trap síncrono desde `TRAP_DEPTH = 0`:

1. se revierte cualquier efecto parcial de la instrucción culpable;
2. `EPC ← PC + 8`;
3. `CAUSE ← código`;
4. `TRAP_DEPTH ← 1`;
5. `PC ← 0x001FF000` (vector de traps de `C3`, siempre `SEALED`).

Un trap con `TRAP_DEPTH = 1` es fatal: el núcleo pasa a estado `HALTED` y
requiere reset del clúster. `iret` solo es válido con `TRAP_DEPTH = 1`; si se
ejecuta fuera de ese contexto genera `TRAP_PRIV_VIOLATION`. `iret` hace
`PC ← EPC`, `TRAP_DEPTH ← 0` y no modifica `R`, `SP`, `T`, `ACC` ni `ZF`.

### 5.4 Telemetría propioceptiva

`telem.rd` captura una ventana de telemetría del chip y la escribe como tile
`.i4` de 64×64 en la SRAM local. Cada muestra es un residuo con signo de 4 bits
(`-8..7`) producido por el tejido de sensores de `silicon_gen9`; la ventana se
selecciona con los 16 bits bajos del registro `Rsel` (`0x0000` = ventana viva
del clúster local) y `Rsel[63:16]` debe ser cero (si no, `TRAP_ILLEGAL_DATA`).
La captura es síncrona respecto de la instrucción: al
retirarse `telem.rd`, los 2048 bytes empaquetados están en SRAM y son
visibles para un `tload.i4` posterior. La telemetría nunca escribe en páginas
`SEALED` ni `ISOLATED`.

### 5.5 Reloj y bajo consumo

`clk.gate Cx, Rmask` solicita el gateo de los dominios indicados por `Rmask`
(bits 0: escalar, 1: tensorial/sistólico, 2: interfaz NoC, 3: controlador de
SRAM) del clúster `Cx`. La máscara debe tener al menos un bit de `[3:0]` y
ningún bit en `[63:4]`. El clúster actual puede gatearse a sí mismo; un
clúster de cómputo (`CLUSTER_ID != 3`) que pretenda gatear otro clúster genera
`TRAP_PRIV_VIOLATION`. `C3` puede gatear cualquier clúster. El gateo se aplica
después de retirar la instrucción y se despierta por interrupción, trama NoC o
reset.

---

## 6. Modelo de seguridad y MMU

### 6.1 Estados de página

| Estado | Lectura | Escritura | Ejecución | DMA/NoC | Quién lo asigna |
|---|---|---|---|---|---|
| `OPEN` | Sí | Sí | Sí | Sí | Reset (páginas 0..23) |
| `SEALED` | Sí | **No** | Sí | Lectura sí; escritura no | Reset (24..31) o `mmu.seal` con `SEAL` |
| `ISOLATED` | **No** | **No** | **No** | **No** | Solo `mmu.seal` con `ISOLATE` |

- `SEALED` es una página inmutable: cualquier `st64`, `tstore`, `dma.pref`
  como destino, `telem.rd` o `noc.rx` que intente escribir en ella genera
  `TRAP_MMU_FAULT`. Las lecturas y la ejecución siguen permitidas.
- `ISOLATED` es cuarentena total: cualquier acceso, incluido el fetch, genera
  `TRAP_MMU_FAULT`. Una página aislada solo vuelve a `OPEN` con reset del
  clúster; v1.0 no ofrece una instrucción de desaislamiento.
- Las transiciones son monótonas: `OPEN → SEALED`, `OPEN → ISOLATED`,
  `SEALED → ISOLATED`. `ISOLATED` es absorbente. Repetir `SEAL` sobre
  `SEALED` es idempotente; repetir `ISOLATE` sobre `ISOLATED` es idempotente.
  `SEAL` sobre `ISOLATED` no la reabre.

### 6.2 Privilegio de escritura de página

`mmu.seal` es la **única** instrucción que escribe `PAGE_STATE`. Su primera
comprobación es:

```text
si CLUSTER_ID != 3  ->  TRAP_PRIV_VIOLATION   (sin efecto alguno)
```

Por tanto, ningún núcleo de `C0`, `C1` o `C2` puede sellar ni aislar páginas,
ni siquiera las propias. El Clúster 3 es el único que puede ejecutar
escrituras de páginas inmutables en la MMU. Esta comprobación es de hardware,
no depende de que el software haya configurado un bit de privilegio.

### 6.3 Política de `mmu.seal`

El segundo operando es un registro escalar `Rpolicy` cuyos bits bajos definen
la operación:

| Bit | Nombre | Efecto |
|---:|---|---|
| 0 | `MMU_SEAL` | Lleva la página a `SEALED` (si estaba `OPEN` o ya `SEALED`) |
| 1 | `MMU_ISOLATE` | Lleva la página a `ISOLATED` (desde cualquier estado no aislado) |
| 2 | `MMU_FLUSH` | Invalida ventanas DMA/NoC pendientes de esa página antes de aplicar el cambio |
| 3..63 | reservado | Deben ser cero; si no, `TRAP_ILLEGAL_DATA` |

Exactamente uno de `MMU_SEAL` o `MMU_ISOLATE` debe estar activo; ambos a la
vez o ninguno genera `TRAP_ILLEGAL_DATA`. `MMU_FLUSH` es opcional y puede
acompañar a cualquiera de los dos. La dirección efectiva debe ser el inicio
exacto de una página de 64 KiB dentro de `[0, 0x1FFFFF]`.

---

## 7. Aceleración tensorial

### 7.1 Semántica común

Sea `A` y `B` matrices `64×64` del mismo `DTYPE` y `C = A · B`:

```text
C[i,j] = Σ(k=0..63) A[i,k] · B[k,j]
```

La suma se acumula en `ACC` según §4.4. La instrucción `sys.mmul` guarda `C`
en un `ACC` (crudo) o en un `T` (cuantizado). `sys.fused` guarda siempre el
crudo en `ACC0` y el resultado final en `Td` tras aplicar, en este orden:

1. `ACT` elemento a elemento (`none`, `relu`, `silu`, `gelu`);
2. `NORM` por filas (`none`, `rms`, `ln`);
3. cuantización al `DTYPE` de salida.

Definiciones exactas (sobre los valores reales de los elementos de `C`):

```text
relu(x) = max(x, 0)
silu(x) = x / (1 + exp(-x))
gelu(x) = 0.5 · x · (1 + erf(x / sqrt(2)))

rms_i  = x_ij / sqrt( (1/64) Σ(k) x_ik² + 2^-12 )
ln_i   = (x_ij - μ_i) / sqrt( (1/64) Σ(k) (x_ik - μ_i)² + 2^-12 )
μ_i    = (1/64) Σ(k) x_ik
epsilon = 2^-12
```

`rms` y `ln` operan por fila, con la fila `i` fija y la suma sobre las 64
columnas `k`. La cuantización usa redondeo al más cercano con empates a par y
saturación al rango del `DTYPE`; para `.t2`, los umbrales son `±0.5` con
empate a `0` (el valor par). La implementación hardware **DEBE** producir el
mismo resultado que esta semántica real para todo valor representable de
entrada; las diferencias de precisión interna solo se admiten si no cambian el
valor cuantizado final.

### 7.2 `sys.mmul`, `sys.fused`, `sys.attn`

- `sys.mmul.dtype DST, Ta, Tb`: producto matricial puro; `ACT` y `NORM` deben
  ser `none`. Si `DST = Tn`, el resultado crudo se cuantiza a `DTYPE` y se
  escribe en `Tn` con `tag = dtype`; `ACC0` conserva el crudo. Si
  `DST = ACCk`, se escribe el crudo en `ACCk` con el modo correspondiente y no
  se toca ningún `T`.
- `sys.fused.dtype[.act][.norm] Td, Ta, Tb`: producto matricial + epílogo
  fusionado en una sola instrucción. `Td` recibe el resultado cuantizado;
  `ACC0` conserva el crudo. Un solo `sys.fused` sustituye la secuencia
  `matmul → activación → normalización → cuantización` y evita escribir y
  releer las matrices intermedias en SRAM.
- `sys.attn.dtype Td, Tq, Tk`: atención escalar de un solo cabezal con
  dimensión 64. Calcula `S = Tq · Tkᵀ` en `ACC1`, aplica
  `softmax(S/8)` por filas y escribe el resultado cuantizado en `Td` con
  `tag = dtype`. La multiplicación posterior por la matriz de valores `V` se
  realiza con `sys.mmul`. `ACT` y `NORM` deben ser `none`.

### 7.3 Fusión de operadores y eliminación de cuellos de botella

En una pila convencional, una capa `Linear → ReLU → RMSNorm` exige, como
mínimo: una llamada de framework, una invocación de runtime, un comando de
acelerador, una escritura del resultado del GEMM en memoria, una lectura para
la activación, otra escritura, otra lectura para la normalización y otra
escritura final. Cada frontera añade latencia de lanzamiento, tráfico de
memoria y una oportunidad de desincronización.

Hölle-ISA elimina esas fronteras en tres niveles:

1. **Fusión dentro del datapath (`sys.fused`):** el resultado del arreglo
   sistólico pasa directamente por la unidad de activación y la unidad de
   normalización, y se cuantiza antes de escribirse en `Td`. La matriz
   intermedia nunca se materializa en SRAM ni cruza el NoC. `ACC0` es el único
   estado intermedio y es local al clúster.
2. **Fusión de transferencia y cómputo (`tload` + `sys.fused`):** los pesos y
   activaciones viven empaquetados en SRAM (`.i4`/`.t2`/`.fp8`/`.i8`); el
   `tload` los desempaqueta al vuelo y el resultado se escribe en un registro
   tensorial. No hay conversión explícita de formato ni bucle de
   desempaquetado en la CPU.
3. **Disparo cognitivo directo (`Neural-to-Action`):** `krn.act.if` consume
   directamente la salida tensorial, calcula la norma de anomalía y decide en
   hardware si debe transferir el control al manejador de kernel. La salida
   de la inferencia no necesita volver a un host, a un planificador ni a una
   interrupción de sistema operativo para convertirse en acción.

El flujo `Neural-to-Action` es:

```text
telemetría → T (tile .i4) → sys.fused (pesos .i4) → T salida
           → krn.act.if (norma > umbral) → manejador en C3
           → mmu.seal (aislamiento) + noc.tx (notificación)
```

Todo el lazo ocurre dentro de `C3` y de su SRAM local; la única salida es la
trama NoC de notificación. No hay intervención de capas superiores, llamadas
al sistema, planificador de host ni espera de respuesta para completar la
contención. La latencia de decisión es la de una instrucción de comparación
reduccional más el salto, no la de un viaje de ida y vuelta al host.

---

## 8. Comunicación NoC y DMA

### 8.1 Trama NoC

- Ancho de bus: 1024 bits = 128 bytes.
- `noc.tx Cdest, [SPbase, #off]`: lee 128 bytes desde SRAM local, los
  encapsula en una trama y los envía a `Cdest`. La lectura se realiza en la
  retirada de la instrucción; la trama se encola en la interfaz NoC y el
  núcleo puede continuar.
- `noc.rx [SPbase, #off], Csrc`: espera una trama de `Csrc`, la escribe en los
  128 bytes indicados y solo entonces retira la instrucción.
- `sync.noc`: espera confirmación de todas las tramas `noc.tx` anteriores y la
  finalización de todos los `noc.rx` anteriores. Es la única garantía de
  entrega observable por el programa.
- Una página `SEALED` puede usarse como origen de `noc.tx`; nunca como destino
  de `noc.rx`. Una página `ISOLATED` no puede usarse ni como origen ni como
  destino.

### 8.2 DMA de prefetch

`dma.pref [SPbase, #off], Rglobal, Rlen` copia `Rlen` bytes desde una
dirección global de 64 bits (`Rglobal`) a la SRAM local en `SPbase + off`.
`Rlen` debe ser múltiplo de 64 y estar en `[64, 2 MiB]` (si no,
`TRAP_ILLEGAL_DATA`); el destino debe caber en SRAM (`TRAP_SRAM_BOUNDS`) y no
cruzar páginas no escribibles (`TRAP_MMU_FAULT`). La operación es asíncrona; el
programa debe ejecutar `sync.mem` antes de consumir los datos. La memoria
global es un espacio opaco gestionado por el controlador de memoria del SoC;
la ISA no permite acceder a ella con `ld64`/`st64`.

### 8.3 Orden de memoria y sincronización

| Instrucción | Alcance | Garantía |
|---|---|---|
| `sync.mem` | SRAM local del clúster | Ordena escrituras locales, DMA, `telem.rd`, `tload`, `tstore` previos |
| `sync.noc` | Interfaz NoC del clúster | Espera confirmación de `noc.tx` y finalización de `noc.rx` previos |
| `sync.sys` | Todos los clústeres | Barrera global: ningún clúster continúa hasta que los 8 núcleos alcanzan la barrera |

`sync.sys` es una barrera de sistema completo; un programa que la ejecute en un
solo núcleo mientras los demás no la alcanzan queda bloqueado. El firmware de
boot de `C3` no la usa en su lazo de propiocepción.

---

## 9. Determinismo y garantías de seguridad

1. **Determinismo numérico:** para un `DTYPE`, unos operandos y unos
   modificadores dados, `sys.mmul`, `sys.fused` y `sys.attn` producen siempre
   el mismo resultado, independientemente de la carga del NoC o del clúster.
   El orden de acumulación está fijado por §4.4 y §7.1.
2. **Aislamiento de memoria:** ninguna instrucción permite direccionar SRAM
   remota; el NoC es el único canal y siempre transporta tramas explícitas de
   128 bytes.
3. **Integridad de pesos:** tras `mmu.seal` con `MMU_SEAL`, cualquier intento
   de modificar la página de pesos (incluido `st64`, `tload`/`tstore` como
   destino, DMA o recepción NoC) falla con `TRAP_MMU_FAULT`.
4. **Contención autónoma:** ante una anomalía, `C3` puede aislar la página de
   cuarentena y notificar a los clústeres de cómputo mediante `noc.tx` sin
   esperar autorización de `C0`..`C2` ni de un host.
5. **No hay escritura de página fuera de `C3`:** la comprobación de
   `CLUSTER_ID` es previa a cualquier efecto de `mmu.seal`.

---

## 10. Resumen del contrato de la ISA

| Dimensión | Decisión vinculante |
|---|---|
| Instrucción | 64 bits fijos, `[63:58] OPCODE`, `[57:54] DTYPE`, `[53:50] ACT`, `[49:47] NORM`, `[46:41] DST`, `[40:35] SRC1`, `[34:29] SRC2`, `[28:0] IMM_OFFSET` |
| Registros | `R0..R15` (64 b), `SP0..SP7` (32 b, SRAM local), `T0..T7` (64×64), `ACC0..ACC3` (64×64×32 b), `C0..C3` (ID de clúster) |
| Memoria | 2 MiB SRAM local por clúster, 32 páginas de 64 KiB, little-endian, sin caché |
| Aritmética tensorial | 64×64×64, acumulación de 32 bits sin desbordamiento, epílogo `ACT → NORM → cuantización` |
| Seguridad | Solo `C3` ejecuta `mmu.seal`; `SEALED` es inmutable; `ISOLATED` es cuarentena total |
| Comunicación | NoC de 1024 bits, tramas de 128 bytes, `noc.tx`/`noc.rx`/`sync.noc` |
| Reacción | `krn.act.if` dispara el manejador desde la salida tensorial sin capas superiores |

---

**Autoría / Copyright:** © 2026 Aggregat 4 - Chile. Distribuido bajo licencia MIT.
