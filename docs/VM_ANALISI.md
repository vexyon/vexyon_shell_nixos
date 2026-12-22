# Màquines virtuals: anàlisi i què decidir

Per a una sessió local de Claude Code. Aquí no s'ha canviat res del
comportament de les VM; és el que s'ha llegit al codi i el que val la pena fer.
**Llegit** = surt del codi. **A mesurar** = cal provar-ho a la torre o al
portàtil: des del núvol no hi ha KVM ni GPU.

## En curt

1. **Windows va lent perquè el definim malament, no per la GPU.** Li falten les
   millores Hyper-V, veu cada vCPU com un processador separat (Windows de
   client només en fa servir 1 o 2) i va amb disc SATA i xarxa e1000e. És el
   canvi més barat i el que més es notarà.
2. **Linux amb 3D va a batzegades perquè cada fotograma passa per la CPU.** Quan
   la GPU que dibuixa la VM és la mateixa que porta la pantalla, SPICE pot
   passar el fotograma sense copiar-lo.
3. **Les guest tools no s'instal·len soles.** A Windows cal obrir el CD i fer
   clic; a Linux cal instal·lar dos paquets a mà.
4. **3D real a Windows només amb passthrough** i una segona GPU.

Ordre recomanat: A → B → C → D → E.

## Com està ara

| Peça | On és | Què fa |
|---|---|---|
| Crear la VM | `services/Vm.qml` `createVm`, `domainXml` | XML escrit a mà segons `osType` (`linux`, `windows`, `win11`) |
| Editar la VM | `rust/src/vm_xml.rs` | filtre XML → XML, una ordre cada cop |
| Iniciar amb 3D | `Vm.start(name, true)` → `gpu3d` | `virsh create` d'un sol cop: virtio-gpu + `egl-headless` + SPICE **sense** GL |
| Opcions 3D | `gl3d` (metadades de la VM) | virgl o Venus, blob, finestra d'1 a 8 GiB |
| Quina GPU | `rust/src/gpu.rs` `offload` | `none`, `off`, `on` (híbrid) o `main` (la GPU ja porta la pantalla) |
| Pantalla | `Vm.openViewer` | `virt-viewer -a --auto-resize=always` |
| Guest tools | `insertGuestTools`, `fetch_guest_tools`, `cfg.vm.guestTools` | ISO virtio-win en un segon CD, només per a Windows |
| OVA, passthrough, xarxes, instantànies | `vm_ova.rs`, `probePci`, `netPlan`, `snap*` | complets; no són el problema |

El que està bé i no s'ha de tocar: CPU `host-passthrough`, TPM i UEFI per a
Windows 11, xarxes, instantànies, clons enllaçats i el consum zero quan el
mòdul està apagat.

## Què falla i per què

### A. Definició de Windows (llegit)

- `<features>` només té `acpi` i `apic`: cap millora Hyper-V.
- `<vcpu>N</vcpu>` sense `<topology>`: N sockets d'un nucli. Windows Home en fa
  servir 1 i Pro 2, encara que n'hi donis 8.
- `<clock offset='utc'/>`: Windows espera l'hora local, i sense `hypervclock`
  consulta el rellotge pel camí lent.
- Disc `sata` i xarxa `e1000e`: emulats sencers. Es va triar perquè Windows no
  porta driver virtio i l'instal·lador no veia el disc.

Proposta per a VM noves de Windows:

```xml
<features><acpi/><apic/>
  <hyperv mode='custom'>
    <relaxed state='on'/><vapic state='on'/><spinlocks state='on' retries='8191'/>
    <vpindex state='on'/><runtime state='on'/><synic state='on'/><stimer state='on'/>
    <reset state='on'/><frequencies state='on'/><tlbflush state='on'/><ipi state='on'/>
  </hyperv>
</features>
<cpu mode='host-passthrough'><topology sockets='1' cores='N' threads='1'/></cpu>
<clock offset='localtime'>
  <timer name='rtc' tickpolicy='catchup'/><timer name='pit' tickpolicy='delay'/>
  <timer name='hpet' present='no'/><timer name='hypervclock' present='yes'/>
</clock>
```

La topologia d'un sol socket va bé per a Linux també. Per a VM que ja
existeixen: un botó «Optimitza per a Windows», amb la VM apagada i sense tocar
el disc ni la xarxa.

### B. 3D de Linux (llegit; la millora és a mesurar)

Avui: la GPU dibuixa → `egl-headless` copia el fotograma a la RAM → SPICE
l'envia → `virt-viewer` el pinta amb la CPU. A 4K són uns 32 MB per fotograma,
prop de 2 GB/s a 60 Hz.

- **Quan `dgpu.state === "main"`** (la torre): SPICE amb
  `<gl enable='yes' rendernode='…'/>` i escolta local, sense `egl-headless`.
  El fotograma es comparteix a la GPU. Risc: que el driver de NVIDIA i
  `virt-viewer` no s'entenguin; llavors, tornar sol al camí d'ara.
- **Quan és `on`** (portàtil híbrid): la VM dibuixa a la NVIDIA i la pantalla
  és de la Intel. Compartir entre dues GPU és el que es trenca. Cal comparar
  el camí d'ara amb dibuixar directament a la iGPU, que pot anar més fluid.
- **Ús normal d'escriptori Linux**: avui, sense el botó, tot es dibuixa amb la
  CPU (llvmpipe). Proposta: opció «3D» per VM, activada per defecte a les VM
  Linux noves si l'equip en té. **El botó «Iniciar amb 3D» es queda.**
- **Venus (Vulkan)**: la documentació de Mesa demana NVIDIA 570.86 o posterior;
  Collabora explicava el gener de 2025 que encara hi havia problemes amb el
  driver propietari. Deixar virgl per defecte, provar Venus i, si la VM no
  arrenca, tornar sol a virgl.

### C. Guest tools (llegit)

- **Windows**: `virtio-win-guest-tools.exe` ja és a l'ISO, però ningú l'executa.
  Amb una instal·lació desatesa (`autounattend.xml` en una ISO petita feta amb
  `xorriso`) Windows carrega els drivers virtio durant la instal·lació i
  executa les eines al primer inici. Això també permet passar a disc i xarxa
  virtio, i per tant arregla la resta del punt A.
- **Linux**: falten `spice-vdagent` i `qemu-guest-agent`. Proposta: una ISO
  petita amb un script que detecta la distribució i els instal·la.
- **Botó «Insereix les guest tools»** al costat d'Expulsa, al gestor i al panell
  de la barra, per a Windows i Linux.
- Dependència nova: `libisoburn` (Arch) i `xorriso` (NixOS). La ISO amb
  respostes conté la contrasenya de l'usuari de Windows: s'ha d'esborrar quan
  acaba la instal·lació i amb la VM.

### D. Disc (llegit)

- Cap disc té `discard='unmap'`: l'espai que esborra el convidat no torna mai a
  l'equip. Afegir `discard='unmap' detect_zeroes='unmap'` a les VM noves.
- A mesurar: `cache='none' io='native'` i un `iothread` per al disc virtio. En
  btrfs (habitual a CachyOS) cal mesurar-ho abans de posar-ho per defecte.

### E. 3D a Windows

- `viogpu3d` continua sent experimental (la PR 943 de virtio-win no consta com a
  fusionada) i demana drivers signats en mode de prova. No recomanat.
- Passthrough: ja està fet i només s'ofereix amb dues GPU. A la torre, si el
  processador té gràfics integrats, la pantalla podria anar a la iGPU i la RTX
  a la VM. Llavors l'escriptori perd la RTX mentre la VM corre.
- A mesurar al portàtil: grups IOMMU i si la NVIDIA té alguna sortida de vídeo.

## El que has de decidir

| Pregunta | Recomanació |
|---|---|
| Instal·lació de Windows desatesa? | Sí, com a casella de l'assistent, activada per defecte i amb usuari i contrasenya demanats allà |
| 3D per defecte a les VM Linux noves? | Sí, si l'equip té GPU compatible, i mantenint el botó |
| «Optimitza» automàticament les VM que ja tens? | No: només amb el botó i la VM apagada |
| Venus per defecte? | No, fins que vagi bé a la teva RTX |
| Passthrough a la torre? | Només si vols jugar dins de Windows |

## Com mesurar-ho

Sempre amb VM de prova, mai amb `Ryoku2` ni cap altra que ja existeixi, i
esborrant-les al final. Sense reiniciar el compositor ni la sessió.

1. **Windows abans i després del punt A**: temps d'arrencada, CPU de l'equip amb
   Windows en repòs (`top`, 2 minuts) i `winsat disk`.
2. **Linux 3D**: `glmark2` i un vídeo a pantalla completa a 4K amb quatre camins:
   sense 3D, l'actual, SPICE GL i la iGPU. Apuntar fotogrames i CPU de `qemu` i
   de `virt-viewer`.
3. **Venus**: `vulkaninfo --summary` i `vkmark` dins del convidat.
4. **Disc**: `fio` dins del convidat i mida del qcow2 després d'esborrar 5 GB.

## Text per enganxar a Claude Code en local

```text
Llegeix AGENTS.md, les últimes entrades de PROJECT_STATE.md i docs/VM_ANALISI.md.
Treballa només a main, als dos repos (vexyon_shell i vexyon_shell_nixos), amb els
fitxers compartits idèntics.

Primer, sense tocar codi: mira el maquinari (GPU, driver, IOMMU, pantalla, sistema
de fitxers de /var/lib/libvirt/images, versions de qemu, libvirt, virglrenderer i
virt-viewer) i fes les mesures de «Com mesurar-ho» amb VM de prova que crees i
esborres tu. No toquis Ryoku2 ni cap VM que ja existeixi, ni reiniciïs el
compositor o la sessió.

Després ensenya'm una taula amb els resultats i què en recomanes, i pregunta'm les
decisions de «El que has de decidir». Amb les meves respostes, fes A, B, C i D en
aquest ordre, mantenint el botó «Iniciar amb 3D», amb els paquets nous als dos
instal·ladors, textos en castellà a I18n.qml i README, CHANGELOG i PROJECT_STATE
al dia. Digues què has provat de debò i què no.
```

## Fonts

- Venus i versió de NVIDIA: <https://docs.mesa3d.org/drivers/venus.html>
- Problemes de Venus amb NVIDIA (gener 2025):
  <https://www.collabora.com/news-and-blog/blog/2025/01/15/the-state-of-gfx-virtualization-using-virglrenderer/>
- virtio-gpu a QEMU: <https://www.qemu.org/docs/master/system/devices/virtio/virtio-gpu.html>
- viogpu3d: <https://github.com/virtio-win/kvm-guest-drivers-windows/pull/943>
