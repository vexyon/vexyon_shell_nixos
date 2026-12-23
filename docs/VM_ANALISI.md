# Màquines virtuals de nivell professional: objectiu i pla

Per a una sessió local de Claude Code, a l'equip amb la GPU. En aquest document
no hi ha cap canvi de codi. **Codi** = llegit al codi font. **Web** = ho diu el
projecte o un informe, no ho hem provat. **A mesurar** = cal provar-ho.

## L'objectiu

Un gestor de VM com VMware Workstation Pro, a Linux:

1. Guest tools instal·lades soles; si falten, el disc es posa sol.
2. Arrossegar fitxers i fer Ctrl+C / Ctrl+V entre l'equip i la VM, en els dos
   sentits, i carpetes compartides.
3. La pantalla de la VM segueix sempre la finestra, a Windows i a Linux.
4. La màxima acceleració 3D **sense treure la GPU a l'equip**.
5. Windows 10, 11 i Server 2019, 2022 i 2025, i tantes distribucions de Linux
   com es pugui.

macOS queda fora: la llicència d'Apple només el permet en màquines Apple.

## Fins on es pot arribar

| | Linux | Windows 11 | Windows 10 i Server |
|---|---|---|---|
| Guest tools soles | sí | sí | sí |
| Pantalla que segueix la finestra | sí | sí | sí |
| Arrossegar fitxers cap a la VM | sí | sí | sí |
| Ctrl+C / Ctrl+V de fitxers | sí | sí, amb eina nostra | sí, amb eina nostra |
| De la VM a l'equip | sí, amb eina nostra | sí, amb eina nostra | sí, amb eina nostra |
| 3D compartint la GPU | sí | sí, **experimental** | no per ara |

«Sí» vol dir que hi ha un camí tècnic conegut, no que ja funcioni.

**VRAM dedicada:** compartint la GPU no es pot reservar un tros de VRAM per a
una VM. La VM en demana quan en necessita. El que sí que es pot triar és la
finestra de memòria (`hostmem`) i, amb el driver de Windows de sota, la quantitat
que Windows veu. Reservar-la de debò demana passthrough o vGPU, que NVIDIA no
ofereix a les GeForce.

## Per què falla cada cosa avui

### Windows no canvia mai de resolució

- Les VM de Windows es creen amb vídeo `qxl` (**codi**, `osVideo`) i ningú
  executa les guest tools: sense driver ni agent, la mida no canvia.
- Amb vídeo virtio, el driver `viogpudo` canvia la mida amb un servei,
  `vgpusrv.exe`, que l'instal·lador oficial copia però **no registra**
  (**web**, RHEL-145606). Es registra amb `vgpusrv.exe -i`.
- Pla: Windows amb vídeo virtio + `viogpudo` + el servei registrat per nosaltres.

### Linux: en uns va i en altres no

- `spice-vdagent` sap canviar la mida amb GNOME i amb X11 (**codi**). A la resta
  depèn que l'escriptori reaccioni quan la pantalla virtual canvia: Xfce (Kali)
  i alguns gestors de finestres sovint no ho fan (**web**).
- Pla: una peça nostra dins del convidat que, quan arriba l'avís de canvi,
  aplica la mida (`xrandr` a X11; l'eina de cada compositor a Wayland).

### Fitxers: ni arrossegar ni Ctrl+C / Ctrl+V

- La shell diu que SPICE no pot copiar fitxers amb Ctrl+C / Ctrl+V. **Això no és
  del tot cert** (**codi**): `spice-gtk` 0.42 i `spice-vdagent` 0.23 ho fan, de
  l'equip a la VM Linux, si el canal WebDAV està obert i dins hi ha
  `spice-webdavd`. El gestor de fitxers de Vexyon ja copia en el format que
  esperen (`text/uri-list`). Falta el que ha d'anar dins de la VM.
- L'agent de Windows només anuncia text i imatges (**web**). Arrossegar fitxers
  cap a la VM sí que hi és, però cal l'agent instal·lat.
- De la VM a l'equip, SPICE no té res.
- L'arrossegament des del gestor de Vexyon fins a `virt-viewer` s'ha de provar.

### 3D de Linux a batzegades

- L'inici normal no té 3D: tot es dibuixa amb la CPU. Per això les animacions de
  Kali o Arch van a salts.
- Amb «Iniciar amb 3D», cada fotograma es copia a la RAM, a SPICE i al visor. A
  4K i 60 Hz són prop de 2 GB/s.

### Windows lent

- Sense millores Hyper-V, un processador per vCPU (Windows de client en fa
  servir 1 o 2), rellotge en UTC i disc i xarxa emulats.

## Solucions

### 1. Eines de convidat de Vexyon («Vexyon Guest Tools»)

La peça que ens acosta a VMware. Un programa petit en Rust, un per a Windows i un
per a Linux, en una ISO nostra, a més dels paquets oficials.

- Instal·la: virtio-win, agent SPICE, WinFsp i `spice-webdavd` a Windows;
  `spice-vdagent`, `qemu-guest-agent`, `spice-webdavd` i els drivers Mesa a Linux,
  amb el gestor de paquets de cada distribució (apt, dnf, pacman, zypper, apk;
  a NixOS, mostra la configuració).
- Registra `vgpusrv` a Windows i corregeix la mida als Linux que no la segueixen.
- Copia fitxers en els dos sentits i els posa al porta-retalls de l'altre costat.
- Canal amb l'equip: un canal virtio propi o `vsock`. **A decidir en local**: cal
  veure quin pot obrir l'usuari sense root amb `qemu:///system` i quin té driver
  de Windows signat. Límits clars: només passen els fitxers que l'usuari copia o
  arrossega; la VM mai pot llegir l'equip pel seu compte, i es pot apagar per VM.
- A l'equip, el procés només existeix mentre la VM està oberta. Res de sondejos.

Per saber si hi són: l'esdeveniment `agent-lifecycle` de libvirt, que la shell ja
rep. Si la VM ha arrencat i l'agent no es connecta, el disc es posa sol i surt un
avís. Botó «Insereix les guest tools» al costat d'Expulsa, al gestor i al panell.

Linux no executa mai un CD sol: si no s'han posat durant la instal·lació, cal
una ordre a dins un cop.

### 2. Instal·lació desatesa

- **Windows 10, 11, Server 2019, 2022 i 2025**: `autounattend.xml` en una ISO
  petita. Carrega els drivers virtio, crea l'usuari i executa les eines al primer
  inici. Permet disc i xarxa virtio des del principi.
- **Linux**: Ubuntu (autoinstall), Debian i Kali (preseed), Fedora i família
  (kickstart), Arch (archinstall). Les altres: instal·lació normal i disc d'eines.
- La ISO porta la contrasenya de l'usuari nou: s'esborra quan acaba i amb la VM.
- Dependència nova: `libisoburn` (Arch) i `xorriso` (NixOS).

### 3. Windows ràpid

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

Validat amb l'esquema de libvirt 12.2. VM que ja existeixen: botó «Optimitza per a
Windows», amb la VM apagada. Disc: `discard='unmap' detect_zeroes='unmap'`; mesurar
`cache='none' io='native'` i `iothread` abans de posar-los per defecte.

### 4. 3D de Linux

En ordre, triat sol segons la GPU i amb retorn automàtic a l'anterior si falla:

| GPU que dibuixa | Camí | Requisits |
|---|---|---|
| Intel o AMD | **context natiu**: la VM fa servir el driver Mesa real | QEMU ≥ 11.0, virglrenderer ≥ 1.3 (Intel) o 1.1 (AMD), kernel ≥ 6.13; a dins kernel ≥ 6.14 i Mesa ≥ 26.1 (Intel) o 25.0 (AMD) |
| NVIDIA | **Venus** (Vulkan) amb OpenGL per sobre (Zink) | driver ≥ 570.86, `blob`, `hostmem` |
| qualsevol | **virgl** (OpenGL), el d'ara | cap |

- **Portàtil (Intel + RTX)**: provar el context natiu a la Intel, que a més és la
  que porta la pantalla. Pot ser el més fluid de tots.
- **Torre (RTX 5080)**: Venus i virgl, amb SPICE GL (`<gl enable='yes'/>`, escolta
  local) per no copiar cada fotograma per la CPU.
- 3D activat per defecte a les VM Linux noves. **El botó «Iniciar amb 3D» es
  queda.**
- Si `virt-viewer` amb SPICE GL no va fi amb NVIDIA, l'alternativa és un visor
  propi en Rust sobre la pantalla D-Bus de QEMU. És feina gran: només si les
  mesures ho demanen.

### 5. 3D de Windows sense passthrough

Aquí el document anterior s'havia quedat curt. Durant el 2026 han sortit drivers
que porten Direct3D de Windows a la GPU de l'equip, que la continua fent servir:

| Projecte | Què dona | Què demana |
|---|---|---|
| [vgpu3d](https://github.com/fastchain/vgpu3d) | D3D 9 a 12, Vulkan, OpenGL. Diu 25.105 punts a GravityMark amb una RTX 4090 | Windows 11 x64, QEMU ≥ 9.2 **sense modificar**, Venus |
| [Triton / viogpu3d](https://github.com/utmapp/viogpu-wddm) | D3D 11 i 12. Compila també per a Windows 10 | QEMU i virglrenderer modificats |
| [vDx](https://github.com/gkoha/vDx) | D3D 11 i 12, provat en una RTX 4060 de portàtil | QEMU, virglrenderer i altres modificats |

**Recomanació: vgpu3d com a opció «3D per a Windows (experimental)» per VM,
apagada per defecte.** És l'únic que va amb el QEMU de la distribució. Abans
d'oferir-lo, provar-lo a la RTX 5080 en una VM temporal. El que s'ha de dir clar a
la pantalla:

- Driver sense signatura de Microsoft: Windows en mode de prova, amb marca
  d'aigua i sense Secure Boot. Jocs amb antitrampes: no.
- Demana `seccomp_sandbox = 0` a QEMU: treu una capa de protecció a **totes** les
  VM. Buscar primer si es pot limitar a una sola.
- El mateix autor diu que és un prototip fet amb IA i que no n'entén l'interior.
  No distribuir-lo dins de Vexyon sense revisar llicències (porta fitxers del WDK
  de Microsoft); millor baixar-lo del seu repositori amb versió i SHA-256 fixats.
- Va per sota de la GPU real i gasta CPU, sobretot a 4K.

Windows 10 i Server: sense 3D fins que Triton funcioni amb un QEMU normal.
Màxim rendiment a Windows: passthrough, que ja existeix i necessita dues GPU.
Partir la Intel del portàtil (SR-IOV): massa verd per ara amb Windows 11.

## Ordre de feina

| Fase | Què | Es dona per feta quan |
|---|---|---|
| 0 | Mirar versions i maquinari, mesurar com està | hi ha una taula amb números |
| 1 | Windows ràpid + vídeo virtio + instal·lació desatesa | Windows 11 i Server 2022 queden a l'escriptori sense tocar res, i la pantalla segueix la finestra |
| 2 | Guest tools de Linux, detecció, disc automàtic i botons | Ubuntu, Debian, Kali Xfce, Fedora i Arch segueixen la finestra |
| 3 | Fitxers: arrossegar i Ctrl+C / Ctrl+V en els dos sentits | un fitxer d'1 GB i una carpeta amb accents arriben idèntics (SHA-256) en els quatre casos |
| 4 | 3D de Linux automàtic i sense còpies | les animacions de Kali i Arch van a 60 Hz, o se sap què ho impedeix |
| 5 | 3D de Windows experimental | dxdiag mostra Direct3D i l'escriptori va fluid a la torre |

Cada fase es puja sencera i provada abans de començar la següent.

## Què has de decidir

| Pregunta | Recomanació |
|---|---|
| Mode de prova de Windows i menys aïllament de QEMU a canvi de 3D? | Només a les VM on ho activis |
| Usuari i contrasenya de les instal·lacions desateses | Demanar-los a l'assistent |
| Canviar les VM que ja tens | Només amb un botó, apagades i amb còpia de la definició |

## Com provar-ho

VM de prova que es creen i s'esborren. Mai `Ryoku2` ni cap altra que existeixi. Sense
reiniciar el compositor ni la sessió.

- Windows: temps d'arrencada, CPU de l'equip amb Windows en repòs, `winsat disk`.
- 3D: `glmark2`, `vkmark` i un vídeo a pantalla completa; fotogrames i CPU de
  `qemu` i del visor. Mirar que l'equip continua fluid mentrestant.
- Pantalla: redimensionar, pantalla completa, dos monitors i escala.
- Disc: `fio` i mida del qcow2 després d'esborrar 5 GB.

## Com ha quedat (23 de desembre de 2026)

El detall i les mesures són a `PROJECT_STATE.md`, una entrada per fase.

| | Linux | Windows 11 | Windows 10 i Server |
|---|---|---|---|
| Guest tools soles | sí | sí | Server 2022 sí; la resta, sense provar |
| Pantalla que segueix la finestra | sí | sí | Server 2022 sí |
| Fitxers cap a la VM (Ctrl+V, arrossegar) | sí | sí | Server 2022: Ctrl+V |
| Fitxers cap a l'equip | Ctrl+C sí; arrossegar, només amb X11 | sí | sense provar |
| Carpeta compartida | sí | sí, com a unitat | Server 2022 sí |
| 3D compartint la GPU | sí, de fàbrica (OpenGL) | pendent d'una decisió | no |

El que el pla donava per bo i no ho és:

- **SPICE GL no és el camí ràpid.** Amb NVIDIA funciona i gasta menys a 4K, però
  QEMU atura la GPU de la VM a cada fotograma. Copiar és el mode per defecte.
- **Venus no arrenca amb el seccomp de libvirt**, ni a Linux ni, per tant, amb
  vgpu3d a Windows: `spawn=deny` no deixa crear el procés que dibuixa. Treure'l
  és per a totes les VM de l'equip, i ho ha de decidir qui el fa servir.

## Text per enganxar a Claude Code en local

```text
Llegeix AGENTS.md, les últimes entrades de PROJECT_STATE.md i docs/VM_ANALISI.md
sencer: és el que vull per a les màquines virtuals. Treballa només a main, als dos
repos (vexyon_shell i vexyon_shell_nixos), amb els fitxers compartits idèntics.

Comença per la fase 0 sense tocar codi: maquinari, GPU i driver, versions de QEMU,
libvirt, virglrenderer, Mesa i virt-viewer, sistema de fitxers dels discos, i les
mesures de «Com provar-ho». Fes servir només VM de prova que creïs i esborris tu. No
toquis Ryoku2 ni cap VM que ja existeixi, ni reiniciïs el compositor o la sessió.
Ensenya'm la taula i pregunta'm «Què has de decidir».

Després fes les fases 1 a 5 en ordre, tot seguit. Cada fase: codi, prova real, textos
en castellà, paquets als dos instal·ladors, README, CHANGELOG, PROJECT_STATE, commit i
push. Comprova les dades marcades com a «web» abans de refiar-te'n. El botó «Iniciar
amb 3D» es queda. Els programes nous, en Rust. Si una cosa no es pot fer, digues-ho amb
la prova i segueix amb la resta.
```

## Fonts

- Requisits del context natiu i de Venus: documentació de virtio-gpu de QEMU,
  <https://github.com/qemu/qemu/blob/master/docs/system/devices/virtio/virtio-gpu.rst>;
  l'opció `drm_native_context` hi és des de la versió 11.0.
- Venus i NVIDIA: <https://docs.mesa3d.org/drivers/venus.html>
- Servei de resolució de Windows: <https://issues.redhat.com/browse/RHEL-145606>
- Agent SPICE de Windows mantingut per la comunitat: <https://github.com/nefarius/vd_agent>
- Mida de pantalla a Xfce: <https://github.com/seife/spice-autorandr>
- SR-IOV d'Intel: <https://www.phoronix.com/news/Intel-SR-IOV-PTL-ARL-State>
