cmake_minimum_required(VERSION 3.21)
project(KomaruGramUpdater LANGUAGES CXX RC)

get_filename_component(telegram "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
add_executable(Updater WIN32
    "${telegram}/SourceFiles/_other/updater_win.cpp"
    "${telegram}/lib_base/base/platform/win/base_windows_safe_library.cpp"
    "${telegram}/Resources/winrc/Updater.rc"
)
target_include_directories(Updater PRIVATE "${telegram}/lib_base")
target_compile_features(Updater PRIVATE cxx_std_20)
target_compile_definitions(Updater PRIVATE UNICODE _UNICODE NOMINMAX)
set_target_properties(Updater PROPERTIES MSVC_RUNTIME_LIBRARY MultiThreaded)
target_link_libraries(Updater PRIVATE delayimp uuid)
foreach(dll user32 advapi32 shell32 ole32 oleaut32 shlwapi)
    target_link_libraries(Updater PRIVATE ${dll})
    target_link_options(Updater PRIVATE /DELAYLOAD:${dll}.dll)
endforeach()
