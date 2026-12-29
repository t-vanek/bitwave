// Build tool only. No GPU or D3D device is required to produce DXBC.
#define NOMINMAX
#include <windows.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <cstdio>
#include "kernels.h"

int wmain(int argc, wchar_t **argv) {
    FILE *out = nullptr;
    if (argc != 2 || _wfopen_s(&out, argv[1], L"wb") != 0)
        return 1;
    for (unsigned i = 0; i < media_cs::count; ++i) {
        Microsoft::WRL::ComPtr<ID3DBlob> code, errors;
        auto hr = media_cs::compile(static_cast<media_cs::Kernel>(i), &code, &errors);
        if (FAILED(hr)) {
            fprintf(stderr, "Shader %u failed (0x%08lx)\n", i, hr);
            if (errors)
                fwrite(errors->GetBufferPointer(), 1, errors->GetBufferSize(), stderr);
            fclose(out);
            return 1;
        }
        fprintf(out, "alignas(16) static const unsigned char cs%u[] = {", i);
        const auto bytes = static_cast<const unsigned char *>(code->GetBufferPointer());
        for (size_t j = 0; j < code->GetBufferSize(); ++j) {
            if (!(j % 24))
                fputc('\n', out);
            fprintf(out, "0x%02x,", static_cast<unsigned>(bytes[j]));
        }
        fputs("\n};\n", out);
    }
    fputs("static const D3D12_SHADER_BYTECODE bytecode[] = {\n", out);
    for (unsigned i = 0; i < media_cs::count; ++i)
        fprintf(out, "    {cs%u, sizeof(cs%u)},\n", i, i);
    fputs("};\n", out);
    bool ok = !ferror(out);
    return fclose(out) == 0 && ok ? 0 : 1;
}
