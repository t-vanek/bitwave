# Mediální knihovny

BitWave.Media.dll obsahuje FFmpeg libavcodec, libavformat a libavutil, revize 37c9f1878fb57eda6c5743f52d4bb2ced63cb603.
Copyright (c) FFmpeg contributors. FFmpeg je dostupný pod licencí GNU LGPL 2.1 nebo novější.
https://ffmpeg.org/ · https://github.com/FFmpeg/FFmpeg/tree/37c9f1878fb57eda6c5743f52d4bb2ced63cb603

BitWave 0.96.3 upravuje konfiguraci AV1, volbu transformace a zápis segmentace v D3D12VA.
Archiv BitWave-FFmpeg.zip obsahuje původní zdroje, změny bitwave-av1.patch a bw_av1_policy.h, volby překladu, objektové soubory a postup nového sestavení knihovny.
Vydání pro Microsoft Store jej obsahuje v adresáři media, k samostatným vydáním patří jako doprovodný archiv.
Úpravy pro vlastní použití a zpětná analýza za účelem ladění těchto úprav jsou povoleny.

AV1, H.264 (AVC) a H.265 (HEVC) kóduje a dekóduje FFmpeg přes D3D12VA. Pro záložní režim AV1 na CPU slouží libaom 3.13.1 (Alliance for Open Media, BSD 2-Clause, licence a PATENTS níže).
Pro AV1, H.264 a H.265 je k dispozici také NVIDIA NVENC (nv-codec-headers 12.2.72.0), AMD AMF 1.5.3 a Intel Quick Sync (oneVPL dispatcher 2.15.0).
Ovladače grafických karet nejsou součástí balíčku. Licenční texty jsou připojeny níže.

VP8 a VP9 kóduje libvpx 1.15.2 (The WebM Project, BSD 3-Clause, licence a PATENTS níže).
Dekódování zajišťuje FFmpeg na CPU nebo u VP9 také přes D3D12VA.
Zachycení plochy používá Windows Graphics Capture.
Převody SDR a HDR, náhledy a výstup pro egui používají shadery DirectX 12.

## Windows Capture 2.0.1

Upravené vytvoření zařízení vybírá pro Windows Graphics Capture stejný adaptér, který používá D3D12. Zdrojový kód a licence jsou ve vendor/wgc.

MIT License

Copyright (c) 2023 NiiightmareXD

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

BitWave používá CPAL 0.16.0 pod licencí Apache 2.0 (CPAL-LICENSE.txt). Lokální úprava ve vendor/cpal zpřístupňuje identifikátor koncového zařízení WASAPI, typ výstupu a stav ztlumení ve Windows.

## BatteryTray

Profily přijímačů v src/audio/receivers.h využívají údaje o modelech a protokolech z projektu [BatteryTray](https://github.com/qu1ncky/BatteryTray).

MIT License

Copyright (c) 2026 qu1ncky

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.


## libopus 1.6.1 a opusic-sys 0.7.9

Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/

## opusic-c 1.6.1

BSD 3-Clause License

Copyright (c) 2024, Douman

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## FFmpeg · GNU Lesser General Public License
