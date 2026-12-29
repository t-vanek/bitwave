# Mediální knihovny

BitWave používá vlastní modul pro AV1 přes Direct3D 12. Rozhraní modulu je v souboru media/dx12.cpp ve zdrojovém balíčku.

Parser AV1 a hardwarové dekódování jsou součástí tohoto modulu v souborech media/parser.h a media/decode.h. Převody barev SDR a HDR provádějí shadery v media/kernels.h a media/compute.h. Výstup scRGB pro HDR displeje zajišťuje media/hdr.h.

Sledování lokálního rozpočtu DXGI a provozní počítadla jsou v media/vram.h. Pravidla pro dimenzování bufferů a předvídání velikosti komprimovaných snímků jsou v media/av1_buffers.h. Syntetický vstup místního testu vzniká v shaderu bez snímání plochy.

Skript media/Build-Media.ps1 při sestavení přeloží pomocí media/compile_shaders.cpp šest variant shaderů a vloží jejich bytecode do knihovny. Diagnostika obnovy grafického zařízení je v media/health.h a správa synchronizačních objektů v media/async.h.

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

BitWave používá CPAL 0.16.0 pod licencí Apache 2.0 (CPAL-LICENSE.txt). Lokální úprava ve vendor/cpal zpřístupňuje identifikátor koncového zařízení WASAPI pro obnovení výběru zvuku.
