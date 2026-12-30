# Hölle-ISA v1.0 — Guía completa de Othila 64 y la suite Hipatia (Hito 4)

**Depende de:** `01_arquitectura.md`, `02_opcodes_y_bits.md` y
`03_gramatica_ebnf.md`.
**Propósito:** documentar de extremo a extremo el lenguaje **Othila 64**
(`.oth`), el lenguaje ensamblador **Othila ISA** (`.hisa`), la imagen
**Othila Image** (`.himg`), los perfiles **Othila Profile** (`.qprf`) y la
suite de herramientas **Hipatia**: compilador `hipatia-64`, ensamblador
`hipatia-asm`, ensamblador de piezas `hipatia-brick`, servidor
`hipatia-lsp` y soporte de editor.

---

## 1. Nomenclatura y flujo de herramientas

La nomenclatura del Hito 4 es simétrica:

| Pieza | Nombre oficial | Archivo / binario |
|---|---|---|
| Lenguaje de alto nivel | **Othila 64** | `*.oth` |
| Compilador principal | **Hipatia 64** | `target/release/hipatia-64` |
| Lenguaje ensamblador | **Othila ISA** | `*.hisa` |
| Ensamblador | **Hipatia ASM** | `target/release/hipatia-asm` |
| Imagen ejecutable | **Othila Image** | `*.himg` |
| Perfil hardware | **Othila Profile** | `*.qprf` |
| Ensamblador de piezas RTL | **Hipatia Brick** | `target/release/hipatia-brick` |
| Servidor de lenguaje | **Hipatia LSP** | `target/release/hipatia-lsp` |
| Extensión de editor | **Othila 64 & Hipatia Toolchain Support** | `editor-ext/` |

El flujo oficial es:

```text
archivo.oth ──hipatia-64 compile──► archivo.hisa ──hipatia-asm──► archivo.himg
      │                                                               │
      └──────────────── hipatia-64 run ───────────────────────────────┘
                        (compila al vuelo y ejecuta en la VM)
```

- `hipatia-64 compile` compila Othila 64 a `.hisa` (con anotaciones
  `;@oth`), lo ensambla con el ensamblador determinista de `holle-isa-core`
  y escribe `.himg`. Emite también las advertencias (`W2010`).
- `hipatia-64 check` verifica sintaxis, tipos, rangos, formas tensoriales,
  privilegios y presupuestos (incluido el peor caso de bucles) sin generar
  binario, con soporte `--diagnostics=json` y salida 2 si hay errores.
- `hipatia-64 run` compila a imagen y la ejecuta en el modelo áureo
  `holle-isa-core::vm::Vm` sin escribir ficheros; `--trace` muestra por
  cada paso o trap la línea `.oth` de origen vía `;@oth`.
- `hipatia-asm` ensambla `.hisa` a `.himg` aplicando **Circuit-Flow** y el
  optimizador de ensamblador.
- `hipatia-brick` enlaza las piezas RTL de `bricks/` en un chip Verilog y su
  socket de placa.
- `hipatia-lsp` ofrece diagnósticos múltiples con rangos reales,
  autocompletado y hover con mapa de fuentes por JSON-RPC sobre `stdio`.

El compilador Othila 64 es un módulo `#![no_std]` sin asignación dinámica:
`asm/holle-isa-core/src/othila_compiler.rs`. Trabaja con tablas de tamaño
fijo y búferes prestados por el llamador, y es reutilizado literalmente por
las CLI y por el LSP.

---

## 2. Estructura de un programa Othila 64

### 2.1 Comentarios y blancos

```text
// comentario de línea hasta el salto de línea
/* comentario de bloque, no anidado */
```

Los espacios, tabuladores y saltos de línea separan tokens. Los
identificadores admiten letras ASCII, dígitos y `_`, comenzando por letra o
`_`. Los caminos con `::` (`geo::quad`, `hw::telem_read`, `prelude::*`) se
reconocen como un solo token lógico. Los literales enteros admiten decimal,
hexadecimal `0x...`, binario `0b...` y separador `_`.

### 2.2 Atributos de nivel superior

```oth
#![cluster(0)]
```

`#![cluster(N)]` fija el clúster que ejecutará el programa (`0..3`). Si se
omite, el valor por defecto es `3` (clúster privilegiado). Un valor fuera de
`0..3` es error de sintaxis `E2001`.

Sobre un `static` se usa:

```oth
#[sram(RO_WEIGHTS, align = 64)]
#[sram(RO_TOPOLOGY)]
#[sram(SCRATCH, align = 256)]
```

- Región `RO_WEIGHTS` o `RO_TOPOLOGY`: se asigna en la sección de solo
  lectura / pesos (base `0x00010000`, máximo 64 KiB).
- Región `SCRATCH` (por defecto si no se indica región): se asigna en la
  zona de trabajo (base `0x00040000`, hasta la base de código `0x00180000`).
- `align`: potencia de dos entre 1 y 65536. La asignación efectiva usa como
  mínimo 256 bytes (`tload`/`tstore`/`telem.rd`/`noc.tx` exigen alineación),
  por lo que `align = 64` se materializa en múltiplos de 256.
- Un `static` con inicializador se lleva siempre a la sección de pesos,
  aunque su región declarada sea `SCRATCH`.
- `#[template]` y `#[inline]` se aceptan como marcas informativas; todas las
  funciones Othila se expanden en línea en el punto de llamada.

### 2.3 Constantes

```oth
const N: i64 = 4;
const THR = 5 * 2;
```

`const` se evalúa en tiempo de compilación con enteros de 64 bits:
`+ - * / %`, comparaciones `== != < <= > >=`, lógica `&& || !`, unario `-`
y casts `as` sobre constantes. Se admiten referencias a otras constantes.
División o módulo por cero son `E2002`. Si se declara un tipo escalar
(`const LIM: u8 = 200;`), el valor debe caber en el rango de ese `ScalarTy`;
en caso contrario se emite `E2002` con el valor esperado/recibido.

### 2.4 Importación de plantillas prelude

```oth
use prelude::neural_blocks;
use prelude::geo_quantum;
use prelude::*;               // importa ambas plantillas
```

Las plantillas son código Othila estático definido en `prelude/`. Se
integran en el AST **sólo si se importan**, y sus funciones no generan
código ni reservan SRAM hasta que se invocan. Las definiciones del usuario
prevalecen sobre las plantillas si comparten nombre.

### 2.5 Tensores estáticos

```oth
static W: Tensor<i4, 64, 64> = fill(1);
static M: Tensor<i4, 64, 64> = [1, 0, 1, 0];
static S: Tensor<i4, 64, 64> = [0; 64];
static Z: Tensor<cfp16, 64, 64>;    // sin inicializador: reserva SRAM
```

- Los dtypes válidos son `fp8`, `i8`, `i4`, `t2`, `ci8` y `cfp16`.
- Todos los tensores son mosaicos de 64×64 (4096 elementos). El tamaño en
  SRAM es `dtype.tile_bytes()`: `i4`/`t2` 2048 B, `fp8`/`i8` 4096 B,
  `ci8` 8192 B y `cfp16` 16384 B.
- La única forma física soportada es `64×64`: `Tensor<i4>` (forma implícita)
  o `Tensor<i4, 64, 64>`. Cualquier otra forma, por ejemplo
  `Tensor<i8, 32, 32>`, se rechaza con `E2004` (“exige forma física 64×64
  del arreglo sistólico”) y un `help` con la forma admitida.
- En los operadores `@` y primitivas tensoriales, los operandos deben tener
  forma compatible (todos los tensores Othila son 64×64); un tensor con
  dtype no compatible se rechaza con `E2002`.
- Los inicializadores se admiten para `Tensor<i4>`:
  - `fill(v)`: rellena los 4096 elementos con `v` (`-8..7`).
  - `[v; n]`: repite `v` `n` veces (`1..4096`); el resto queda a cero.
  - `[v0, v1, ...]`: lista explícita (hasta 4096 elementos); el resto queda
    a cero.
  - Al emitir, cada fila de 32 bytes se escribe como directiva `.i4row`
    (dos elementos `i4` por byte, el primero en el nibble bajo).
- Un inicializador en un dtype distinto de `i4` es `E2007`.
- Los `static` sin inicializador no emiten datos de pesos aunque residan en
  `RO_WEIGHTS`/`RO_TOPOLOGY`; la memoria se considera reservada en esa
  región (cero lógico en la imagen).

### 2.6 Funciones

```oth
fn dense(w: Tensor<i4>, x: Tensor<i4>) -> Tensor<i4> {
    return relu(w @ x);
}

fn main() {
    let x = hw::telem_read();
    noc::send(C1, dense(W, x), 0x21);
    return;
}
```

- Parámetros: hasta 8, con tipo `Tensor<dtype>`, `Acc`, escalar (`i64`,
  `u64`, `i32`, `u32`, `i16`, `u16`, `i8`, `u8`, `usize`, `Scalar`, `Page`,
  `Qubit`, `i4`), `bool` o `void` en retorno.
- Retorno con `-> tipo` (o `void` omitido). La última expresión de un
  bloque puede actuar como valor de retorno si el bloque pertenece a una
  función con tipo de retorno.
- `main` no admite parámetros. Si no se declara `main` pero hay sentencias
  de nivel superior, se construye implicitamente un `main` con ellas.
- La llamada a funciones es por **inlining** (no hay pila ni salto de
  llamada); la profundidad máxima de expansión es 16 (`E2006` si se supera,
  lo que también detecta recursión).

### 2.7 Sentencias

```oth
let x = expr;                  // inferencia de tipo
let y: Tensor<i4> = expr;      // tipo explícito
x = expr;                      // asignación a variable existente
if cond { ... } else { ... }
if cond { ... } else if cond2 { ... }
when decision.exceeds(5) { ... }
for i in 0..N { ... }
return expr;
return;
{ ... }                        // bloque anidado
expr;                          // expresión con efecto
```

- `when decision.exceeds(umbral)` es azúcar para un condicional que usa la
  instrucción `krn.act.if`: compara `max|T|` del tensor frente al umbral
  escalar y ejecuta el bloque en el caso verdadero. `decision` se refiere al
  último tensor producido por la expresión anterior; también puede usarse
  directamente un nombre de tensor: `when y.exceeds(5) { ... }`. `exceeds`
  es el único método de usuario soportado.
- `for i in a..b`: las cotas deben ser constantes (`0 <= a <= b` y
  `b - a <= 1_000_000`). Se emite un bucle en `.hisa` con la variable
  `i` en un registro escalar. El compilador calcula el **peor caso exacto**
  de ciclos como `3 + N * (B + 4)` (con `N = b - a` iteraciones y `B` el
  coste del cuerpo) y multiplica por `N` el coste `qpu_ns` del cuerpo; el
  presupuesto `COHERENCE_NS` se comprueba contra ese peor caso acumulado.
  Ejemplo: un cuerpo con `qpu::topo(0)` + `qpu::gate("rx", 0, 1571)` cuesta
  780 ns por iteración, por lo que 3 iteraciones consumen 2340 ns y en un
  perfil con `COHERENCE_NS=1000` producen `E2005` (“disponible 1000 ns,
  peor caso acumulado 2340 ns”).
- El analizador se recupera ante errores a nivel de sentencia usando `;`
  como punto de sincronización: un error de sintaxis en una sentencia no
  impide seguir verificando las siguientes, de modo que `hipatia-64 check`
  y el LSP pueden informar de varios diagnósticos a la vez.
- Los bloques se analizan con liberación de variables muertas: los registros
  se reciclan en cuanto una variable deja de usarse. Al salir de un bloque
  se restauran los registros del ámbito exterior.

### 2.8 Expresiones

Precedencia de menor a mayor:

1. `||`
2. `&&`
3. `== != < <= > >=`
4. `+ -`
5. `* / % @`
6. unarios `- !`
7. casts `expr as ScalarTy` (asociativos por la izquierda; ligan más fuerte
   que `* / % @` y más débil que unario, de modo que `-1 as i16` es
   `-(1 as i16)` y `a * b as u8` es `a * (b as u8)`)
8. primarias: literal entero, cadena, `true`/`false`, identificador,
   llamada `f(args...)`, método `x.exceeds(y)`, paréntesis `(expr)`.

### Tipos escalares (`ScalarTy`)

Los tipos escalares explícitos son `i64`, `u64`, `i32`, `u32`, `i16`, `u16`,
`i8` y `u8` (además de alias como `usize`, `Scalar`, `Page`, `Qubit`, `i4`
en parámetros/retornos).

| Tipo | Rango |
|---|---|
| `i64` | `-2^63 .. 2^63-1` |
| `u64` | `0 .. 2^64-1` |
| `i32` | `-2147483648 .. 2147483647` |
| `u32` | `0 .. 4294967295` |
| `i16` | `-32768 .. 32767` |
| `u16` | `0 .. 65535` |
| `i8` | `-128 .. 127` |
| `u8` | `0 .. 255` |

- `let x: u8 = 300;` (o una asignación/constante tipada fuera de rango)
  emite `E2002` con el tipo esperado, el rango y el valor recibido, y un
  `help` que sugiere ajustar el valor o usar un cast explícito.
- `let x = expr;` sin tipo mantiene la inferencia de tipo existente; los
  `let` inmutables con valor constante se usan para plegar casts.
- Los casts `expr as Tipo` convierten entre tipos escalares. Si la
  expresión es plegable en compilación (literal, constante o `let`
  inmutable con valor conocido), el cast se pliega con truncado/ajuste al
  ancho destino: `300 as u8` → `44`, `200 as i8` → `-56`, `-1 as i16` →
  `-1`.
- Los casts dinámicos (sobre valores no constantes) sólo se admiten como
  identidad `i64`/`u64`; un cast dinámico a un tipo más estrecho se rechaza
  con `E2007` y un `help` que indica que debe usarse un valor plegable.

Reglas de tipado y descenso:

- `+ - == != && ||` sobre escalares se traducen a secuencias de
  instrucciones escalares. `* / % < <= > >=` sólo se admiten si la expresión
  completa es plegable en tiempo de compilación; en caso contrario se
  rechazan con `E2007`.
- El operador `@` realiza el producto tensorial 64×64. El dtype de salida se
  deduce del operando complejo o del primero no vacío (`i4 @ i4 -> i4`,
  `cfp16 @ ... -> cfp16`, etc.). Sin epílogo emite `sys.mmul` (64 ciclos) y
  puede escribir en `T0..T7` o en un acumulador `ACC0..ACC3`.
- Los literales enteros se cargan con `mov` si caben en 29 bits con signo
  (`0 <= v <= 0x1FFF_FFFF`; negativos hasta `-0x1FFF_FFFF` con `mov #0` +
  `sub`). Fuera de ese rango: `E2006`.
- Los literales de cadena sólo son válidos como nombre de puerta en
  `qpu::gate`.

### 2.9 Fusión de epílogos (`sys.fused`)

Las funciones `relu(x)`, `silu(x)`, `gelu(x)` y `rms_norm(x)` son epílogos
fusionables. Deben envolver, directa o anidadamente, un producto `a @ b`:

```oth
let h = relu(w @ x);                  // sys.fused.i4.relu       (68 ciclos)
let y = rms_norm(relu(w @ x));        // sys.fused.i4.relu.rms   (68 ciclos)
let s = silu(w @ x);                  // sys.fused.i4.silu
let g = gelu(w @ x);                  // sys.fused.i4.gelu
let n = rms_norm(w @ x);              // sys.fused.i4.rms
```

- Se permite como máximo una activación (`relu`/`silu`/`gelu`) y una
  normalización (`rms_norm`) por cadena; duplicarlas es `E2002`.
- El resultado es un único `sys.fused.<dtype>[.<act>][.<norm>]` de 68 ciclos
  frente a `sys.mmul` (64) más el epílogo separado, y cuenta en el informe
  como `fusions`.
- Envolver otra cosa que no sea `@` con estas funciones es `E2007`.
- El compilador informa `fusions` y el ciclo estimado exacto.

### 2.10 Asignación de registros y SRAM

La asignación es automática y sin colisiones:

| Recurso | Cantidad | Uso |
|---|---|---|
| `R0..R15` | 16 | escalares, umbrales, direcciones, iteradores |
| `T0..T7` | 8 | tensores 64×64 |
| `ACC0..ACC3` | 4 | acumuladores (`sys.mmul`, `geo.quad`) |
| `SP0..SP6` | 7 | punteros de memoria (se usan bajo petición, p. ej. `SP6` para página MMU dinámica) |
| `SP7` | 1 | base global 0 de direcciones SRAM; nunca se modifica |

Si se agotan los registros disponibles se emite `E2006` con la línea/columna.
Los `static` se cargan a un registro `T` con `tload` cuando se usan en una
expresión tensorial (y se evita recargarlos si ya están en registro). Los
resultados temporales se liberan al terminar cada expresión; los `let` se
liberan cuando dejan de usarse.

Mapa de la SRAM de 2 MiB usado por Hipatia 64:

| Rango | Tamaño | Contenido |
|---|---|---|
| `0x00010000..0x00020000` | 64 KiB | Sección de pesos / datos `RO_WEIGHTS`/`RO_TOPOLOGY` inicializados (`.i4row`), límite `OTH_MAX_WEIGHT_BYTES` |
| `0x00028000..0x00028800` | 2 KiB | Búfer de telemetría `hw::telem_read` / `hw::bios_mask` |
| `0x00030000..0x00030080` | 128 B | Trama NoC de salida (`tstore` + `noc.tx`) |
| `0x00032000..0x00032008` | 8 B | Metadato `tag` de `noc::send` (`st64`, alu. 256 por `tstore`) |
| `0x00038000..0x00040000` | 32 KiB | Búfer de copia tensorial (`tstore`/`tload`, hasta 16 KiB por tensor) y configuración de `qpu.topo` |
| `0x00040000..0x00180000` | 1,25 MiB | `static` en región `SCRATCH` (alineación mínima 256) |
| `0x00180000..0x00188000` | 32 KiB | Código `.hisa` (máx. 4096 instrucciones de 8 B; `OTH_CODE_RESERVE`) |
| `0x00188000..0x00200000` | — | Reserva libre fuera del ensamblado Othila |

Restricciones de desbordamiento:

- Superar 64 KiB en la sección de pesos: `E2004` (“sección de pesos Othila”).
- Superar la zona `SCRATCH` antes de `0x00180000`: `E2004`.
- Superar 4096 instrucciones o la SRAM de 2 MiB al emitir: `E2004`.
- `static` duplicado o página MMU desalineada / fuera de rango: `E2002` /
  `E2004` según el caso.

### 2.11 Primitivas hardware de Othila 64

Todas las primitivas son llamadas `namespace::nombre(...)` y se traducen a
instrucciones de Hölle-ISA. Los ciclos indicados son los que el compilador
usa para el informe `est_cycles` y el presupuesto QPU.

#### Tensores y matemáticas

| Primitiva | Firma / argumentos | `.hisa` | Ciclos | Resultado |
|---|---|---|---|---|
| `a @ b` | dos tensores | `sys.mmul.<dt>` | 64 | `Tensor` (o `Acc` si el destino es `ACC`) |
| `relu/silu/gelu/rms_norm(x)` | envuelve `a @ b` | `sys.fused.<dt>...` | 68 | `Tensor` fusionado |
| `geo::pyth_norm(t)` | 1 tensor | `geo.pyth.norm` | 128 | `Tensor<fp8>` |
| `geo::pyth_dist(a, b)` | 2 tensores | `geo.pyth.dist` | 128 | `Tensor<fp8>` |
| `geo::pyth_hyp(a, b)` | 2 tensores | `geo.pyth.hyp` | 128 | `Tensor<fp8>` |
| `geo::vec_cross(a, b)` | 2 tensores | `geo.vec.cross` | 128 | `Tensor<fp8>` |
| `geo::quad(v, m)` | 2 tensores | `geo.quad ACCn` | 512 | `Acc` |
| `math::fft(t)` | 1 tensor | `math.fft.<dt>` | 4096 | `Tensor<ci8>`/`Tensor<cfp16>` |
| `math::cordic(t, theta)` | tensor + escalar | `math.cordic.<dt>` | 64 | `Tensor<ci8>`/`Tensor<cfp16>` |
| `bio::align(a, b)` | 2 tensores | `bio.align.i8` | 2048 | `Tensor<i8>` |

Notas:
- `math::fft` y `math::cordic` conservan el dtype complejo de la entrada
  (`ci8`/`cfp16`); si la entrada no es compleja producen `cfp16`.
- `geo::pyth_dist` y `geo::pyth_hyp` comparten el opcode `geo.pyth` con
  sufijo distinto; el ensamblador los acepta como `geo.pyth.dist`/`.hyp`.
- `geo::vec_cross` se emite como `geo.vec.cross` (el mnemónico acepta la
  forma `geo.vec.*`).

#### Red / memoria / reloj / hardware

| Primitiva | Firma | `.hisa` | Ciclos | Notas |
|---|---|---|---|---|
| `noc::send(dest, tensor, tag)` | `dest` ∈ `C0..C3`, `C_QPU` o constante `0..4`; `tag` escalar | `tstore` + `st64 tag` + `sync.mem` + `noc.tx` | 16+1+4+32 | `dest` se codifica como `C0..C_QPU` |
| `noc::wait()` / `noc::sync()` | sin args | `sync.noc` | 16 | cierra la trama pendiente |
| `hw::telem_read()` | sin args o selector opcional | `telem.rd` + `tload.i4` | 8+16 (sel=1: 1+16) | vuelca 2 KiB en `0x28000` y carga `Tensor<i4>` |
| `hw::bios_mask()` | sin args | `telem.rd` con sel=1 + `ld64` | 1+1 | devuelve la máscara BIOS de discovery |
| `mmu::seal(page[, policy])` | página alineada a 64 KiB; `policy` 1=sellar, 2=aislar | `mmu.seal` | 32 | sólo Clúster C3; `mmu::isolate(page)` es alias con policy=2 |
| `clk::gate(dest, mask)` | `dest` clúster; `mask` 1..15 | `clk.gate` | 8 | sólo Clúster C3 |
| `qpu::topo(cfg)` | `cfg` 0..15 | `qpu.topo` | `TOPO_NS` del perfil | abre ventana QPU y reinicia `qpu_ns` |
| `qpu::gate(...)` | ver §2.12 | `qpu.gate.*` | `n_nativas × GATE_NS` | exige perfil QPU |
| `qpu::meas(mask)` | máscara de qubits | `qpu.meas` | `READOUT_NS` | devuelve `Tensor<i4>`; abre `qpu.topo` si falta |
| `qpu::sync()` | sin args | `qpu.sync` | 1 | cierra la ventana coherente |

Detalles importantes:

- **`noc::send`**: el bus NoC mide 1024 bits = **128 B** y `noc.tx` transmite
  exactamente una ventana de 128 B. El compilador copia el tensor completo
  con `tstore` en `0x00030000`, escribe el `tag` en el metadato SRAM
  adyacente `0x00032000` con `st64` y emite `sync.mem` + `noc.tx` de 128 B.
  El `tag` **no viaja dentro de la trama**: es metadato SRAM; el motor NoC
  de la ISA transporta sólo la ventana de 128 B desde la dirección EA. Si
  el tensor supera 128 B (todos los tensores 64×64: `i4`/`t2` 2048 B,
  `fp8`/`i8` 4096 B, `ci8` 8192 B, `cfp16` 16384 B), se emite la
  advertencia estructurada **`W2010`** (“contrato NoC 128 B”) con el rango
  real del argumento tensor de `noc::send`, el tamaño del tensor y un `help` que
  recuerda dividir el envío en tramas de 128 B y que el tag reside en
  `0x32000`. `W2010` no impide compilar ni ejecutar y no cambia el
  comportamiento de los programas existentes (`tests/neural_net_c0.oth`
  sigue emitiendo un `noc.tx C1` y el tag `0x21` en `0x32000`). Si al
  terminar `main` queda un envío sin `noc::wait()`, el compilador emite
  automáticamente el `sync.noc` final.
- **`hw::telem_read(sel)`**: el selector `sel` (constante o registro) se
  carga en un `R`; el valor constante `1` selecciona discovery con coste 1,
  cualquier otro usa coste 8. El resultado es siempre `Tensor<i4>` leído de
  `0x00028000`.
- **`mmu::seal`/`mmu::isolate`**: `page` es una dirección de byte alineada a
  64 KiB (`0x00000`, `0x10000`, ..., `0x1F0000`), no un número de página.
  Si es constante se valida en compilación y se emite `[SP7, #page]`; si es
  dinámica se carga en `SP6` y el `mmu.seal` usa `[SP6, #0]` (al ser
  ejecutado por el clúster C3, la VM valida alineación y rango en runtime).
  Llamar a `mmu::seal`/`mmu::isolate` fuera de `#![cluster(3)]` es error de
  compilación `E2003`.
- **`clk::gate`** exige `#![cluster(3)]` (`E2003` fuera de C3) y máscara
  constante en `1..15` si procede.
- **Barreras**: `sync.mem` se emite sólo cuando hay una escritura tensorial
  pendiente antes de una lectura (`tstore` de copia o NoC); `sync.noc` se
  emite en `noc::wait()`, al final de `main` si queda tráfico pendiente, y
  forma parte del protocolo de envío. El informe cuenta las barreras en
  `barriers`.

### 2.12 Cuántica: `qpu::topo`, `qpu::gate`, `qpu::meas`, `qpu::sync`

Todas las primitivas `qpu::` exigen un perfil con nodo QPU
(`substrate != silicon`); con `silicon_gen9` se rechazan con `E2007`.
Además, los argumentos de forma de `qpu::gate` deben ser constantes de
compilación (nombre de puerta, qubits y ángulo/número de argumentos):

| Forma | Significado | Argumentos constantes |
|---|---|---|
| `qpu::gate("h", q0)` | Hadamard | `q0 ∈ 0..7` |
| `qpu::gate("rx", q0, mrad)` | rotación X | `q0 ∈ 0..7`, ángulo en miliradianes |
| `qpu::gate("ry", q0, mrad)` | rotación Y | ídem |
| `qpu::gate("rz", q0, mrad)` | rotación Z | ídem |
| `qpu::gate("cnot", q0, q1)` | CNOT | `q0,q1 ∈ 0..7` |
| `qpu::gate("cz", q0, q1)` | CZ | ídem |
| `qpu::gate("phase", q0, q1, mrad)` | fase controlada | `q0,q1` y ángulo |

- La puerta lógica se descompone con `QProfile::decompose_gate` en puertas
  nativas del sustrato; la latencia es `n_nativas * GATE_NS` y se reporta
  como `qpu_ns`.
- `qpu::topo(cfg)` valida `cfg ∈ 0..15`; el sustrato `fixed_lattice`
  (`qpu_cryogenic`) exige `cfg = 0` (`E2002`). Cada `qpu::topo` abre una
  nueva ventana y reinicia el contador `qpu_ns` al coste `TOPO_NS`.
- Si se usa `qpu::gate` o `qpu::meas` sin `qpu::topo` previo, se emite
  automáticamente un `qpu.topo` con `cfg = 0` y coste `TOPO_NS`.
- `qpu::meas(mask)` devuelve `Tensor<i4>` y suma `READOUT_NS` a la ventana.
- El compilador comprueba tras cada operación que `qpu_ns <= COHERENCE_NS`
  del perfil activo; si se excede se emite **`E2005`** en la línea/columna
  de la operación que desborda, con el mensaje estructurado `COHERENCE_NS
  disponible <X> ns, peor caso acumulado <Y> ns`. Al final de `main`, si
  la ventana sigue abierta, se emite `qpu.sync` (1 ciclo) y se cierra.
- Dentro de un bucle `for` con cotas constantes, el presupuesto se calcula
  sobre el **peor caso**: el coste de todas las operaciones QPU del cuerpo
  se multiplica por el número de iteraciones (y se acumula con el resto de
  ventanas). Así un bucle de 3 iteraciones de 780 ns exige 2340 ns de
  coherencia aunque en tiempo de ejecución alguna rama no llegue a
  ejecutarse.

---

## 3. Perfiles hardware `.qprf`

Los perfiles son ficheros de texto `clave=valor` con comentarios `#` o `;`.
El formato es el mismo del histórico `.qdrv`; todas las herramientas aceptan
también `.qdrv` por compatibilidad retroactiva, aunque la extensión oficial
del Hito 4 es `.qprf`.

Claves reconocidas (insensibles a mayúsculas/minúsculas):

| Clave | Valores | Descripción |
|---|---|---|
| `name` | texto ≤ 32 B | nombre del perfil (impreso en informes y cabecera `.himg`) |
| `substrate` | `silicon`, `rubidium`, `photonic`, `cryogenic` (alias: `silicon_gen9`, `rubidium_tweezers`, `neutral_atoms`, `photonic_fusion`, `superconducting`) | sustrato; cualquier valor distinto de `silicon` activa el nodo QPU |
| `mobility` | `dynamic_tweezers`, `stream_pipeline`, `fixed_lattice` | estrategia de movilidad/descomposición |
| `COHERENCE_NS` | entero ≥ 0 | presupuesto máximo de la ventana QPU en ns |
| `GATE_NS` | entero | latencia de una puerta nativa |
| `READOUT_NS` | entero | latencia de medición |
| `TOPO_NS` | entero | latencia de reconfiguración/`qpu.topo` |
| `MAX_QUBITS` | 0..8 | qubits máximos |
| `NATIVE` | lista separada por comas: `rx,ry,rz,h,cnot,cz,phase` | puertas nativas del sustrato |
| `version`, `description` | texto | metadatos informativos ignorados |

Validaciones del parser:
- Línea sin `=` → `QDRV_SYNTAX`.
- `substrate` desconocido → `QDRV_SUBSTRATE`; sin `substrate` →
  `QDRV_NO_SUBSTRATE`.
- `mobility` desconocida → `QDRV_MOBILITY`.
- Número inválido → `QDRV_NUM`; `MAX_QUBITS > 8` → `QDRV_QUBITS`.
- `NATIVE` con puerta desconocida → `QDRV_NATIVE`.
- Clave desconocida → `QDRV_KEY`.
- Perfil QPU con `COHERENCE_NS = 0` → `QDRV_NO_COHERENCE`.
- `name` de más de 32 bytes → `QDRV_NAME_LONG`.

La API `parse_profile_text(text)` (en `holle_isa_core::othila_compiler`)
convierte los errores del parser en un `Diagnostic` con código `E2001`
para el LSP.

Perfiles incluidos en `profiles/`:

| Perfil | Sustrato | Movilidad | `COHERENCE_NS` | `GATE_NS` | `READOUT_NS` | `TOPO_NS` | Nativas |
|---|---|---|---|---|---|---|---|
| `silicon_gen9.qprf` | silicon | stream_pipeline | 0 | 0 | 0 | 0 | — |
| `qpu_rubidium_tweezers.qprf` | rubidium | dynamic_tweezers | 6400 | 120 | 180 | 420 | RY, RZ, CZ |
| `qpu_rubidium_tight.qprf` | rubidium | dynamic_tweezers | 1000 | 120 | 180 | 420 | RY, RZ, CZ |
| `qpu_photonic.qprf` | photonic | stream_pipeline | 2200 | 35 | 60 | 90 | RZ, H, CZ |
| `qpu_cryogenic.qprf` | cryogenic | fixed_lattice | 50000 | 20 | 40 | 300 | RX, RY, RZ, H, CNOT, CZ, PHASE |

Descomposición nativa (`native_count`/`decompose_gate`):

| Sustrato | RX | RY | RZ | H | CNOT | CZ | PHASE |
|---|---|---|---|---|---|---|---|
| cryogenic | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| rubidium | 3 | 3 | 1 | 3 | 4 | 1 | 1 |
| photonic | 3 | 3 | 1 | 1 | 3 | 1 | 1 |

Uso del perfil en las CLI:
- `--profile ruta/al/perfil.qprf`: si el argumento termina en `.qprf`/`.qdrv`
  o contiene un separador de ruta, se lee como fichero.
- Si no, se selecciona un perfil incorporado por nombre (subcadena, sin
  distinguir mayúsculas): `rubidium`, `photonic`, `cryogenic`; cualquier
  otro valor usa `silicon_gen9`.
- Sin `--profile`, el perfil por defecto es `silicon_gen9`.

---

## 4. Diagnósticos del compilador Othila 64

| Código | Constante | Significado |
|---|---|---|
| `2001` | `E_OTH_SYNTAX` | sintaxis Othila inválida (tokens, atributos, `#![cluster]`, `use`, inicializadores, etc.) |
| `2002` | `E_OTH_TYPE` | tipo incompatible, dtype inválido, constante requerida, página MMU desalineada, puerta QPU inválida |
| `2003` | `E_OTH_PRIVILEGE` | `mmu::seal`/`mmu::isolate`/`clk::gate` en un clúster distinto de C3 |
| `2004` | `E_OTH_SRAM_OVERFLOW` | desbordamiento de sección de pesos, SRAM de 2 MiB o código; página MMU fuera de 2 MiB |
| `2005` | `E_OTH_COHERENCE` | presupuesto `COHERENCE_NS` del perfil QPU excedido |
| `2006` | `E_OTH_LIMIT` | límites del compilador (tokens, AST, registros agotados, inmediato de 29 bits, recursión/profundidad, rango `for`) |
| `2007` | `E_OTH_UNSUPPORTED` | primitiva/función desconocida, operador dinámico no soportado, cast dinámico estrecho no plegable, QPU en perfil sin QPU, inicializador no `i4` |
| `2010` | `W_OTH_NOC_CONTRACT` | **advertencia**: tensor > 128 B enviado con `noc::send`; el bus sólo transporta una ventana de 128 B y el tag es metadato SRAM en `0x32000` |

### Diagnósticos estructurados y multi-diagnóstico

Cada `Diagnostic` de `diag.rs` contiene:

- rango real `línea:col_inicio - línea:col_fin` (las columnas del rango
  estructurado son de inicio y fin exclusivo, base 1; el texto CLI muestra
  la columna final como inclusiva);
- `code` numérico (`E2001..E2007`, `W2010`), severidad (`error`/`warning`),
  título legible (`othila_code_name`), mensaje de hasta 160 B y `help` de
  hasta 160 B;
- los errores de una sentencia cubren la sentencia completa y los
  diagnósticos de primitivas usan el rango real de la llamada.

El analizador usa recuperación a nivel de sentencia (`;`): un error
sintáctico o semántico no detiene el análisis, por lo que una misma
compilación puede devolver varios diagnósticos (`Diagnostics` es una tabla
fija `#![no_std]` de hasta 16 entradas, deduplicadas). Las APIs nuevas
`check_othila`, `compile_othila_to_hisa_diags`,
`compile_othila_to_image_diags` y `inspect_othila` exponen todos los
diagnósticos y el mapa de fuentes; las APIs históricas `verify_othila` y
`compile_othila_to_hisa` conservan su firma y devuelven el primer error.

Formato de diagnóstico de `hipatia-64` (texto; los errores van a `stdout`
en `check`/`compile` y resumen a `stderr`; salida 2 si hay errores):

```text
multi.oth:3:5: error: E2002 (tipo Othila): valor 300 fuera de rango: tipo esperado u8 (rango 0..255) y recibido entero literal/constante 300 [rango 3:5-3:21]
  ayuda: ajusta el valor al rango del tipo declarado o usa un cast explícito `expr as Tipo`
```

Con `--diagnostics=json` se emite un array JSON puro con
`file`, `code`, `code_name`, `severity` (1 error, 2 warning),
`severity_name`, `line`, `column`, `end_line`, `end_column`,
`range.start`/`range.end` (base 0, formato LSP) y `message`/`help`.

Formato de error de `hipatia-asm`:

```text
3:1: E1002 mnemónico desconocido
```

Límites fijos del compilador (`#![no_std]`): 8192 tokens, 4096
expresiones, 2048 sentencias, 256 bloques, 64 funciones, 512 estáticos,
64 constantes, 8 parámetros/argumentos, 160 símbolos en ámbito, 32768
valores en el pool de inicializadores (hasta 4096 por `static`), 512
sentencias por bloque y profundidad de inlining 16.

---

## 5. Plantillas prelude

Ubicación: `prelude/neural_blocks.oth` y `prelude/geo_quantum.oth`. Se
incrustan en el compilador con `include_str!`, por lo que el binario no
necesita leer ficheros externos. Importarlas sin invocarlas no emite ni una
instrucción ni reserva SRAM: el programa compilado es idéntico al mismo
programa sin `use`.

### 5.1 `prelude::neural_blocks`

| Función | Firma | Implementación | Coste |
|---|---|---|---|
| `dense_i4` | `(w: Tensor<i4>, x: Tensor<i4>) -> Tensor<i4>` | `rms_norm(relu(w @ x))` | un `sys.fused.i4.relu.rms` = 68 ciclos |
| `dense_relu_i4` | `(w: Tensor<i4>, x: Tensor<i4>) -> Tensor<i4>` | `relu(w @ x)` | un `sys.fused.i4.relu` = 68 ciclos |
| `mlp_i4_2layer` | `(w1, x, w2: Tensor<i4>) -> Tensor<i4>` | `h = rms_norm(relu(w1 @ x)); return relu(w2 @ h)` | dos `sys.fused.i4` = 136 ciclos |

### 5.2 `prelude::geo_quantum`

| Función | Firma | Implementación | Coste |
|---|---|---|---|
| `bloch_rotate` | `(state: Tensor<cfp16>, theta: i64) -> Tensor<cfp16>` | `math::cordic` | 64 ciclos |
| `potential_quadratic` | `(v: Tensor<i4>, m: Tensor<i4>) -> Acc` | `geo::quad` | 512 ciclos |
| `qec_syndrome_decode` | `(syn: Tensor<i4>) -> Tensor<cfp16>` | `math::fft` | 4096 ciclos |
| `bloch_norm` | `(state: Tensor<cfp16>) -> Tensor<fp8>` | `geo::pyth_norm` | 128 ciclos |
| `vector_cross` | `(a: Tensor<i4>, b: Tensor<i4>) -> Tensor<fp8>` | `geo::vec_cross` | 128 ciclos |
| `bloch_distance` | `(a: Tensor<fp8>, b: Tensor<fp8>) -> Tensor<fp8>` | `geo::pyth_dist` | 128 ciclos |

Al ser funciones Othila, se inlinean en la llamada y heredan el tipado
estricto de argumentos (por ejemplo, `dense_i4` exige `Tensor<i4>` en
ambos operandos y `bloch_distance` exige `Tensor<fp8>`).

---

## 6. Othila ISA (`.hisa`) generado

Hipatia 64 emite un `.hisa` legible por `hipatia-asm` con:

- comentarios `;`;
- directiva `.org` para la sección de pesos (`0x00010000`) y para el código
  (`0x00180000`);
- directivas `.i4row 0x<64 hex>` para cada fila de 32 B de pesos (128 filas
  para dos tensores `i4` de 64×64);
- etiqueta `_start:`, etiquetas locales `L0:`, `L1:`… de saltos y bucles;
- directivas `;@oth <línea>:<col_ini>-<línea>:<col_fin> <función_o_expresión>`
  antes de cada bloque generado, que mapean instrucciones `.hisa` a su
  origen `.oth` (las usa `hipatia-64 run --trace`, el hover del LSP y
  `inspect_othila`); el ensamblador las ignora por ser comentarios `;`;
- instrucciones de Hölle-ISA y mnemónicos de supercálculo/QPU/NoC/MMU.

Ejemplo real de `tests/neural_net_c0.oth` (se omiten las 128 líneas
`.i4row`, todas con `0x1111...1111` para `fill(1)`):

```hisa
; Othila 64 -> Othila ISA (.hisa) generado por Hipatia 64
; perfil=silicon_gen9 cluster=0
; SP7 se mantiene en 0 como base de direcciones globales SRAM
; Sección de datos/RO_WEIGHTS asignada por Hipatia 64 (4096 bytes)
.org 0x00010000
; (128 líneas .i4row de 32 bytes; p. ej. .i4row 0x1111...1111)
.org 0x00180000
_start:
;@oth 17:5-17:30 let x
mov R0, #0
telem.rd [SP7, #0x28000], R0
tload.i4 T0, [SP7, #0x28000]
;@oth 21:5-21:38 let y
tload.i4 T2, [SP7, #0x10000]
tload.i4 T3, [SP7, #0x10800]
;@oth 20:5-20:36 let h
sys.fused.i4.relu.rms T4, T2, T0
;@oth 21:5-21:25 return
sys.fused.i4.relu T1, T3, T4
jmp L1
L1:
;@oth 24:5-24:28 noc::send
mov R0, #33
tstore.i4 [SP7, #0x30000], T1
st64 [SP7, #0x32000], R0
sync.mem
noc.tx C1, [SP7, #0x30000]
;@oth 25:5-25:17 noc::wait
sync.noc
;@oth 26:5-26:12 return
jmp L0
L0:
halt
```

Observaciones:
- `SP7` vale 0 y actúa como base para todas las direcciones SRAM.
- Cada anotación `;@oth` precede al bloque de instrucciones que genera la
  sentencia (el inlining puede desordenar ligeramente los `let` respecto al
  fuente, como en `let y`/`let h`, pero cada instrucción queda atribuida a
  su línea original).
- El tensor `y` ocupa 2048 B y `noc.tx` sólo transporta la ventana de
  128 B de `0x30000`; por eso `check` y `compile` emiten `W2010` (24:19,
  argumento tensor de `noc::send`) sin impedir la compilación.
- El tag `0x21` (33) se escribe en el metadato `0x32000` con `st64`.
- Las dos capas se fusionan en `sys.fused.i4.relu.rms` y
  `sys.fused.i4.relu` (cada una 68 ciclos).
- El `tload` en ráfaga: tras el primer `tload` a un destino distinto, los
  siguientes `tload` consecutivos cuestan 1 ciclo en el modelo de latencia
  del ensamblador (el primer `tload` cuesta 16).

`hipatia-asm` aplica Circuit-Flow (`circuit_flow::preprocess`) al `.hisa`
antes de ensamblar y permite `--opt-level 0|1` para que el ensamblador
optimice y planifique el flujo. Su salida es un `.himg` idéntico al que
produce `hipatia-64` si se ensambla el mismo `.hisa` con el mismo perfil y
nivel de optimización.

---

## 7. Binarios CLI oficiales

### 7.1 `hipatia-64`

```text
hipatia-64 compile <archivo.oth> [--profile <perfil.qprf>]
                   [--emit-hisa <salida.hisa>] [--opt-level 0|1]
                   [--diagnostics=json|text] -o <salida.himg>

hipatia-64 check <archivo.oth> [--profile <perfil.qprf>]
                 [--diagnostics=json|text]

hipatia-64 run <archivo.oth> [--profile <perfil.qprf>]
               [--inject-anomaly] [--inject-qpu-noise] [--max-steps N]
               [--trace]
```

`compile` escribe el `.himg` y, si se pide `--emit-hisa`, el `.hisa`
intermedio (con las anotaciones `;@oth` del mapa de fuentes). Imprime:

```text
compile OK: neural.himg (16 palabras, 4096 bytes de pesos, entry=0x00180000)
profile=silicon_gen9 cluster=0 instructions=16 fusions=2 barriers=2 est_cycles=236 qpu_ns=0 sram_used=0x180080
emit-hisa OK: neural.hisa (10231 bytes)
aviso: tests/neural_net_c0.oth:24:19: W2010 (contrato NoC 128 B): ...
```

`check` valida el fuente sin emitir `.himg` ni `.hisa`. En modo texto
imprime todos los diagnósticos con su rango y `ayuda:` y termina con
`check OK: <archivo> (errores=0, advertencias=N)` o
`check FAIL: <archivo> (errores=N, advertencias=M)`; sale con 0 si no hay
errores (aunque haya advertencias `W2010`) y con 2 si hay errores. Con
`--diagnostics=json` emite en ambos subcomandos un array JSON puro con todos
los diagnósticos (varios errores y advertencias en una sola pasada) y los
campos descritos en §4; en `check --diagnostics=json` los errores también
dejan el código de salida en 2.

`run` compila el `.oth` al vuelo, carga la imagen en la VM y ejecuta el
clúster declarado con el límite de pasos `--max-steps` (por defecto 4096).
Con `--trace` ejecuta instrucción a instrucción e imprime por cada paso
`trace: step=N pc=0x... oth=<archivo>:<línea>:<col> <ini>-<línea>:<col_fin>
[<etiqueta>] linea=<línea>` usando las anotaciones `;@oth`, y ante un trap
`trace: TRAP <TRAP> pc=0x... oth=... [<etiqueta>] linea=<línea>`; el trap
también aparece en la salida `run` y en `stderr` (`trap arquitectónico:`).
Opciones de inyección de la VM:
- `--inject-anomaly`: fuerza el pico de telemetría que activa los kernels
  `krn.act.if` (respuesta de seguridad/aislamiento).
- `--inject-qpu-noise`: inyecta ruido en las mediciones QPU.

Salida típica:

```text
run OK: profile=silicon_gen9 cluster=0 steps=16 cycles_cluster0=236 cycles_total=236 trap=none halted=true
pages sealed=[1, 24, 25, 26, 27, 28, 29, 30, 31] isolated=[] noc_tx=1 noc_dest=1 qpu_gates=0 qpu_meas=0 qpu_ns=0 budget_ns=0
tensors: T0[0]=... T1[0]=... T2[0]=... T3[0]=... ACC0[0]=...
```

Códigos de salida: 0 OK; 2 error de uso/compilación/fichero; 3 trap de VM o
error de carga.

### 7.2 `hipatia-asm`

```text
hipatia-asm <archivo.hisa> [--profile <perfil.qprf>] [--opt-level 0|1] -o <salida.himg>
```

Aplica Circuit-Flow, ensambla y escribe el `.himg`. Imprime:

```text
hipatia-asm OK: salida.himg (16 palabras, 4096 bytes de pesos, entry=0x00180000)
profile=silicon_gen9 opt_level=0 fused=0 reordered=0 saved_cycles=0
```

### 7.3 `hipatia-brick`

```text
hipatia-brick [--bricks c3,c0,systolic,noc_ring,qpu_bridge]
              [--bios-mask <hex>] -o <chip.v> [--socket <socket.v>]
```

- `--bricks` (o `--enable` repetido) elige las piezas de `bricks/` en orden;
  sin argumento usa el conjunto completo `c3,c0,systolic,noc_ring,qpu_bridge`.
- `--bios-mask` acepta hexadecimal (prefijo `0x` opcional); por defecto
  `0x140F`.
- `-o` por defecto `rtl/holle_assembled_chip.v`; `--socket` por defecto
  `holle_gen9_socket.v` en el mismo directorio que la salida.
- `--help` muestra la ayuda y sale con 0.
- Reutiliza `brick_linker::assemble_chip`, que incrusta las piezas sin
  `` `include `` y respeta las marcas `` `ifndef SYNTHESIS``/`(* blackbox *)`
  para Yosys.

Ejemplo:

```text
hipatia-brick OK: chip.v (128813 bytes) + socket.v (4327 bytes)
bricks=c3,c0,systolic,noc_ring,qpu_bridge flags=0x3F bios_mask=0x000000000000140F
```

---

## 8. Hipatia LSP

`hipatia-lsp` es un servidor JSON-RPC 2.0 sobre `stdio`, sin dependencias
externas. Reutiliza el parser/verificador `#![no_std]` del compilador
(`check_othila` e `inspect_othila`), el ensamblador para `.hisa` y
`parse_profile_text` para `.qprf`.

Capacidades anunciadas en `initialize`:

```json
{
  "capabilities": {
    "textDocumentSync": 1,
    "completionProvider": { "triggerCharacters": [":", ".", "_"] },
    "hoverProvider": true
  },
  "serverInfo": { "name": "hipatia-lsp", "version": "1.0.0" }
}
```

Métodos soportados:

| Método | Comportamiento |
|---|---|
| `initialize` | responde capacidades y `serverInfo` |
| `initialized` | notificación, sin respuesta |
| `textDocument/didOpen` | registra el documento y publica diagnósticos |
| `textDocument/didChange` | sincronización completa (`textDocumentSync=1`), republica diagnósticos |
| `textDocument/didClose` | elimina el documento y publica `diagnostics: []` |
| `textDocument/completion` | lista estática de keywords Othila, `R0..R15`, `T0..T7`, `ACC0..ACC3`, `SP0..SP7`, `C0..C3/C_QPU`, `PRIMITIVES`, funciones y epílogos del prelude, y `sys.fused` |
| `textDocument/hover` | en `.oth`: mapa de fuentes de la línea (`origen`, rango, `tipo inferido` y `ciclos estimados`) más la ayuda contextual de primitivas, epílogos, funciones prelude y keywords; en `.hisa`: mnemónicos (incluidos prefijos con modificadores como `sys.fused.*`, `math.fft.*`, `geo.pyth.*`, `qpu.gate.*`) y la anotación `;@oth` vigente como mapa de fuentes |
| `shutdown` | marca apagado y responde `null` |
| `exit` | termina con código 0 si hubo `shutdown`, 1 en caso contrario |

Diagnósticos LSP:
- En `.oth`: usa `check_othila`, por lo que publica **todos** los errores
  de la pasada (varios por archivo gracias a la recuperación por `;`), cada
  uno con `severity: 1`, `source: "hipatia-lsp"`, `code` numérico
  `E_OTH_*` (2001..2007), `code_name`, `help`, `range.start`/`range.end`
  reales en base 0 (LSP) y mensaje con título + explicación + ayuda. Las
  advertencias `W2010` no se publican en el LSP (se ven en
  `hipatia-64 check`); el LSP reserva `severity: 1` para los errores.
- En `.hisa`: errores del ensamblador (`E1xxx`) con rango de línea/columna.
- En `.qprf`: errores de perfil (`QDRV_*`) convertidos a diagnóstico
  `E2001`.
- Al abrir/cambiar un `.qprf`, el servidor actualiza el `active_profile`
  (si el perfil es válido) y **republica los diagnósticos de todos los
  `.oth` abiertos**, de modo que un presupuesto `COHERENCE_NS` más estricto
  puede convertir un programa QPU válido en `E2005` en caliente (también en
  bucles, por el peor caso).

Ejemplo mínimo de sesión:

```text
→ initialize {"capabilities":{}}
← {"jsonrpc":"2.0","id":1,"result":{"capabilities":{...},"serverInfo":{...}}}
→ initialized {}
→ textDocument/didOpen {"textDocument":{"uri":"file:///x.oth","languageId":"othila","version":1,"text":"..."}}
← {"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":"file:///x.oth","version":1,"diagnostics":[]}}
→ textDocument/hover {"textDocument":{"uri":"file:///x.oth"},"position":{"line":20,"character":16}}
← {"jsonrpc":"2.0","id":3,"result":{"contents":{"kind":"markdown","value":"`mlp_i4_2layer` — prelude ..."}}}
→ shutdown null
← {"jsonrpc":"2.0","id":4,"result":null}
→ exit null
```

---

## 9. Extensión de editor

`editor-ext/` publica la extensión **Othila 64 & Hipatia Toolchain Support**
(versión 2.0.0):

- `package.json`: lenguaje `othila-64` con extensiones `.oth`, `.hisa`,
  `.himg`, `.qprf`, `.holle` y `.qdrv`; asociaciones de fichero y gramática
  TextMate `syntaxes/holle-isa.tmLanguage.json` (scope
  `source.othila-64`).
- `language-configuration.json`: comentarios de línea `//` y de bloque
  `/* */` para Othila, resaltado de paréntesis/llaves y plegado.
- La gramática resalta keywords Othila, atributos `#![...]`/`#[...]`,
  directivas `.org`/`.i4row`, registros (`R/T/ACC/SP/Q`), mnemónicos
  Hölle-ISA, primitivas `geo::`, `math::`, `bio::`, `qpu::`, `noc::`,
  `mmu::`, `clk::`, `hw::`, números y comentarios.

No se incluye `README.md` ni ficheros de flujos GitHub en el repositorio,
conforme al alcance del Hito 4.

---

## 10. Ejemplos verificados

Los tres programas de `tests/*.oth` compilan, ensamblan y se ejecutan en la
VM. Los valores siguientes son los verificados por
`cargo test --release --workspace` y por las CLI oficiales.

### 10.1 `tests/neural_net_c0.oth` — MLP `.i4` en Clúster 0

Programa completo:

```oth
// Hito 4 — Red neuronal Othila 64 en Clúster 0.
// MLP de dos capas cuantizadas .i4 con epílogos fusionados y salida por NoC.
// Compila y ejecuta con el perfil por defecto silicon_gen9.
#![cluster(0)]

use prelude::neural_blocks;

// Pesos .i4 de las dos capas en la región RO_WEIGHTS (2 x 2048 B).
#[sram(RO_WEIGHTS, align = 64)]
static W1: Tensor<i4, 64, 64> = fill(1);

#[sram(RO_WEIGHTS, align = 64)]
static W2: Tensor<i4, 64, 64> = fill(1);

fn main() {
    // Entrada .i4 de 64x64 desde telemetría (2048 B -> tload.i4).
    let x = hw::telem_read();

    // MLP fusionado: h = rms_norm(relu(W1 @ x)); y = relu(W2 @ h)
    // cada capa es un único sys.fused.i4 (68 ciclos).
    let y = mlp_i4_2layer(W1, x, W2);

    // Salida por NoC hacia el clúster C1 con etiqueta de trama.
    noc::send(C1, y, 0x21);
    noc::wait();
    return;
}
```

Compilación y ejecución verificadas:

```text
$ hipatia-64 compile tests/neural_net_c0.oth --emit-hisa neural.hisa -o neural.himg
compile OK: neural.himg (16 palabras, 4096 bytes de pesos, entry=0x00180000)
profile=silicon_gen9 cluster=0 instructions=16 fusions=2 barriers=2 est_cycles=236 qpu_ns=0 sram_used=0x180080
emit-hisa OK: neural.hisa (10231 bytes)

$ hipatia-64 run tests/neural_net_c0.oth
run OK: profile=silicon_gen9 cluster=0 steps=16 cycles_cluster0=236 cycles_total=236 trap=none halted=true
pages sealed=[1, 24, 25, 26, 27, 28, 29, 30, 31] isolated=[] noc_tx=1 noc_dest=1 qpu_gates=0 qpu_meas=0 qpu_ns=0 budget_ns=0
```

Hechos verificados por los tests:
- dos `sys.fused.i4` (`.relu.rms` y `.relu`), ningún `sys.mmul`;
- tres `tload` (telemetría + dos pesos) y un `noc.tx C1`;
- 128 directivas `.i4row`, 4096 bytes de pesos en `0x00010000`;
- trama NoC de 128 B idéntica a `mem[0x30000..0x30080]` y tag `0x21` en
  `mem[0x32000..0x32008]`;
- el tensor `.i4` de salida ocupa 2048 B, por lo que `check`/`compile`
  emiten la advertencia `W2010` en el rango 24:19-24:27 del argumento tensor
  de `noc::send`, sin error ni cambio de comportamiento;
- cada bloque del `.hisa` va precedido de su anotación `;@oth` (por ejemplo
  `;@oth 24:5-24:28 noc::send`), que `run --trace` y el LSP usan como mapa
  de fuentes;
- el `.hisa` intermedio y el `.himg` coinciden con los generados por
  `hipatia-asm` a partir del mismo `.hisa`.

### 10.2 `tests/propioception_c3.oth` — seguridad y sello MMU en C3

Programa completo:

```oth
// Hito 4 — Propiocepción y seguridad en Clúster 3.
// Sella la página de pesos, evalúa la red densa .i4 sobre telemetría y,
// si el kernel detecta un pico (decision.exceeds), aísla la página 16
// y notifica a C0 por NoC. Ejecutar con --inject-anomaly para forzar el pico.
#![cluster(3)]

use prelude::neural_blocks;

#[sram(RO_WEIGHTS, align = 64)]
static W: Tensor<i4, 64, 64> = fill(1);

fn main() {
    // Sellar la página 1 (0x00010000) que contiene los pesos RO.
    mmu::seal(0x00010000);

    let x = hw::telem_read();
    let y = dense_i4(W, x);

    // Kernel de decisión: si max|y| > 5 se dispara la respuesta de seguridad.
    when decision.exceeds(5) {
        // Aislar la página 16 (0x00100000) en cuarentena total.
        mmu::seal(0x00100000, 2);
        noc::send(C0, y, 0x33);
        noc::wait();
    }
    return;
}
```

Resultados verificados:

- Compilación: 25 palabras, 2048 B de pesos, `instructions=25`, `fusions=1`,
  `barriers=2`, `est_cycles=240`, `sram_used=0x1800C8`, `.hisa` de 5439 B.
- `hipatia-64 run` sin anomalía:

```text
run OK: profile=silicon_gen9 cluster=3 steps=11 cycles_cluster3=136 cycles_total=136 trap=none halted=true
pages sealed=[1, 24, 25, 26, 27, 28, 29, 30, 31] isolated=[] noc_tx=0 noc_dest=0 ...
```

- `hipatia-64 run --inject-anomaly`:

```text
run OK: profile=silicon_gen9 cluster=3 steps=24 cycles_cluster3=239 cycles_total=239 trap=none halted=true
pages sealed=[1, 24, 25, 26, 27, 28, 29, 30, 31] isolated=[16] noc_tx=1 noc_dest=0 ...
```

- El kernel `krn.act.if T1, R0, L4` dispara el aislamiento de la página 16
  (`PagePerm::Isolated`) y el envío a C0 con tag `0x33`.
- `mmu::seal`/`clk::gate` fuera de C3 producen `E2003`; `mmu::seal` con
  página dinámica usa `mov SP6, R` y se valida en runtime.

### 10.3 `tests/hybrid_bio_quantum.oth` — híbrido bio/geo/cuántico

Programa completo:

```oth
// Hito 4 — Carga híbrida biología/geometría/cuántica en Clúster 0.
// Reutiliza las plantillas geo_quantum (sin reservar SRAM ni código hasta
// invocarlas): FFT de síndrome QEC, rotación CORDIC de Bloch, norma y
// distancia geométrica, producto vectorial, alineamiento biológico y
// energía potencial cuadrática. Compatible con el perfil silicon_gen9.
#![cluster(0)]

use prelude::geo_quantum;

#[sram(RO_WEIGHTS, align = 64)]
static A: Tensor<i4, 64, 64> = fill(1);

#[sram(RO_WEIGHTS, align = 64)]
static B: Tensor<i4, 64, 64> = fill(2);

fn main() {
    let syndrome = hw::telem_read();

    // Decodificador QEC mediante FFT 64x64 (4096 ciclos).
    let spectrum = qec_syndrome_decode(syndrome);

    // Rotación de estado de Bloch con CORDIC complejo (64 ciclos).
    let rotated = bloch_rotate(spectrum, 1571);

    // Geometría y energía: norma, distancia, cruz y forma cuadrática.
    let norm = bloch_norm(rotated);
    let dist = bloch_distance(norm, norm);
    let cross = vector_cross(A, B);
    let energy = potential_quadratic(A, B);

    // Biología: alineamiento de dos secuencias .i4 (2048 ciclos).
    let aligned = bio::align(A, B);

    // Enviar la métrica resultante por NoC a C1.
    noc::send(C1, dist, 0x44);
    noc::wait();
    return;
}
```

Compilación y ejecución verificadas:

```text
run OK: profile=silicon_gen9 cluster=0 steps=31 cycles_cluster0=7259 cycles_total=7259 trap=none halted=true
pages sealed=[1, 24, 25, 26, 27, 28, 29, 30, 31] isolated=[] noc_tx=1 noc_dest=1 ...
```

El `.hisa` contiene `math.fft.cfp16`, `math.cordic.cfp16`, `geo.pyth.norm`,
`geo.pyth.dist`, `geo.vec.cross`, `geo.quad ACC0`, `bio.align.i8` y
`noc.tx C1`, con tag `0x44` en `0x32000`. El programa usa 4096 B de pesos
(dos `static` `i4`) y el perfil por defecto sin nodo QPU.

### 10.4 Ejemplo QPU verificado (perfil `qpu_rubidium_tweezers.qprf`)

```oth
#![cluster(3)]
fn main() {
    qpu::topo(0);
    qpu::gate("h", 0);
    qpu::gate("cnot", 0, 1);
    let m = qpu::meas(1);
    return;
}
```

- Compila con `profile=qpu_rubidium_tweezers cluster=3 instructions=9
  qpu_ns=1440 sram_used=0x180048` (9 palabras, 0 bytes de pesos).
- `.hisa`: `qpu.topo [SP7, #0x38000], R0`, `qpu.gate.h Q0`,
  `qpu.gate.cnot Q0, Q1`, `mov R0, #1`, `qpu.meas T0, R0`, `qpu.sync`,
  `halt`.
- Ejecución: `cycles_cluster3=1445`, `qpu_gates=2`, `qpu_meas=1`,
  `qpu_ns=1442`, `budget_ns=6400`, `T0[0]=1.0000`.
- El mismo programa con `--profile profiles/qpu_rubidium_tight.qprf`
  (`COHERENCE_NS=1000`) falla en compilación con `E2005` en la segunda
  puerta (coste acumulado `420 + 360 + 360 = 1140 > 1000`).
- Con `silicon_gen9` falla con `E2007` (perfil sin nodo QPU).

---

## 11. Pruebas de aceptación del Hito 4

La batería `cargo test --release --workspace` incluye:

| Suite | Archivo | Cobertura |
|---|---|---|
| Núcleo Othila | `asm/holle-isa-core/tests/hito4.rs` | compilación `.hisa`/`.himg` y ejecución de los 3 `.oth`; fusión `sys.fused` 68 ciclos; fusión de epílogos; tag NoC; sellos/aislamiento y anomalía; privilegios C3; overflow de pesos/scratch (2 MiB); coherencia QPU con perfiles normal/tight; perfil no-QPU; preludes sin overhead; `use prelude::*`; página MMU dinámica |
| CLI `hipatia-64` | `asm/hipatia-64/tests/cli.rs` | `compile` con `--emit-hisa`, `--profile`, `--opt-level`; `run` de los 3 programas, `--inject-anomaly`, errores `E2003` y uso |
| CLI `hipatia-asm` | `asm/hipatia-asm/tests/cli.rs` | `.hisa` → `.himg` idéntico al ensamblador interno; perfil `.qprf` y `--opt-level`; errores de ensamblado con línea/código; uso |
| CLI `hipatia-brick` | `asm/hipatia-brick/tests/cli.rs` | enlace de piezas con `--bricks`/`--bios-mask`; salida Verilog + socket; comparación byte a byte con `rtl/holle_assembled_chip.v`; conjunto por defecto; error de pieza; `--help` |
| LSP | `asm/hipatia-lsp/tests/lsp.rs` | protocolo `initialize`/`initialized`/`didOpen`/`didChange`/`didClose`/`completion`/`hover`/`shutdown`/`exit`; diagnósticos `.oth`, `.hisa`, `.qprf`; `E2003`, `E2004`, `E2005`; republicación al cambiar `.qprf`; hover `.oth` y `.hisa` |
| Hitos 1–3 | `hito2.rs`, `hito3.rs` y `tb/run_lockstep.sh` | se mantienen sin regresiones (6 tests de hito2, 6 de hito3, lockstep 6/6 y Yosys sin latches) |

Verificación adicional de aceptación:

```bash
cargo test --release --workspace
bash tb/run_lockstep.sh
```

La regresión lockstep debe terminar en
`LOCKSTEP GLOBAL PASS (6/6 configuraciones)`: compara la traza de cada
instrucción retirada y los checkpoints de estado final del RTL (simulado con
Icarus Verilog) frente al modelo áureo Rust, incluyendo los programas de
`tests/` y el perfil QPU tight y normal.

---

## 12. Resumen de garantías y límites

- **Sin heap**: todo el compilador Othila 64 (lexer, AST, análisis,
  asignación y emisión) usa arreglos fijos y búferes del llamador; compila
  con `#![no_std]`.
- **Determinismo**: la misma entrada, perfil y nivel de optimización
  produce los mismos `.hisa` y `.himg` byte a byte; `hipatia-asm` sobre el
  `.hisa` emitido reproduce el `.himg` de `hipatia-64`.
- **SRAM**: mapa fijo sin colisiones; límites comprobados en compilación
  (64 KiB pesos, 1,25 MiB scratch, 32 KiB código/4096 instrucciones, 2 MiB
  total).
- **Privilegios**: `mmu::seal`/`mmu::isolate` y `clk::gate` sólo se
  compilan para `#![cluster(3)]` (`E2003`).
- **QPU**: presupuesto `COHERENCE_NS` comprobado en compilación (`E2005`);
  primitivas QPU rechazadas en perfiles sin QPU (`E2007`); ventana abierta
  con `qpu::topo`, reiniciada por cada `qpu::topo`, cerrada por `qpu::sync`
  o automáticamente al final de `main`.
- **No soportado deliberadamente**: literales reales, recursión (se detecta
  por profundidad de inlining), métodos distintos de `.exceeds`, operadores
  dinámicos `* / % < <= > >=` (sólo plegables en constantes),
  inicializadores de `static` para dtypes distintos de `i4`, y acceso a
  ficheros en tiempo de compilación Othila (las plantillas se incrustan).

---

**Autoría / Copyright:** © 2026 Aggregat 4 - Chile. Distribuido bajo licencia MIT.
