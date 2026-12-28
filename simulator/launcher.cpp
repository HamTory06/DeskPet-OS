#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <shellapi.h>
#include <filesystem>
#include <string>
#include <vector>

namespace fs = std::filesystem;

static int fail_start() {
    MessageBoxW(nullptr,
        L"실행 파일과 runtime, deskpet, vendor 폴더를 한곳에 풀고 다시 실행해 주세요.",
        L"DeskPet OS 1.0", MB_OK | MB_ICONERROR);
    return 1;
}

// Load a private interpreter in this Windows process. No shell, external service
// or system Python installation is involved.
int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int) {
    wchar_t filename[32768]{};
    const auto n = GetModuleFileNameW(nullptr, filename, ARRAYSIZE(filename));
    if (!n || n >= ARRAYSIZE(filename)) return fail_start();
    try {
        const auto root = fs::path(filename).parent_path();
        const auto runtime = root / L"runtime";
        if (!SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS)
            || !SetCurrentDirectoryW(root.c_str())
            || !AddDllDirectory(runtime.c_str())
            || !AddDllDirectory((root / L"PySide6").c_str())
            || !AddDllDirectory((root / L"shiboken6").c_str()))
            return fail_start();
        const auto lib = LoadLibraryExW((runtime / L"python314.dll").c_str(), nullptr,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
        if (!lib) return fail_start();
        using Entry = int (__cdecl *)(int, wchar_t **);
        const auto entry = reinterpret_cast<Entry>(GetProcAddress(lib,"Py_Main"));
        if (!entry) return fail_start();
        int count = 0;
        auto args = CommandLineToArgvW(GetCommandLineW(), &count);
        if (!args) return fail_start();
        std::vector<std::wstring> words{ filename, L"-I", L"-B", L"-X", L"utf8", L"-m", L"deskpet" };
        for (int i=1; i<count; ++i) words.emplace_back(args[i]);
        LocalFree(args);
        std::vector<wchar_t*> argv;
        for (auto& word : words) argv.push_back(word.data());
        int size = static_cast<int>(argv.size());
        argv.push_back(nullptr);
        return entry(size, argv.data());
    }
    catch (...) { return fail_start(); }
}
