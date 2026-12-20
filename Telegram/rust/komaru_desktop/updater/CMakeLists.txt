cmake_minimum_required(VERSION 3.21)
project(KomaruGramUpdater LANGUAGES CXX RC)

get_filename_component(telegram "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
set(updater_sources
    "${telegram}/SourceFiles/_other/updater_win.cpp"
    "${telegram}/lib_base/base/platform/win/base_windows_safe_library.cpp"
)
add_executable(Updater WIN32 ${updater_sources}
    "${telegram}/Resources/winrc/Updater.rc"
    "../icon.rc"
)
target_include_directories(Updater PRIVATE "${telegram}/Resources/art")
add_executable(test_updater_win ${updater_sources} "${telegram}/SourceFiles/tests/test_updater_win.cpp")
target_include_directories(test_updater_win PRIVATE "${telegram}/SourceFiles")
foreach(target Updater test_updater_win)
    target_include_directories(${target} PRIVATE "${telegram}/lib_base")
    target_compile_features(${target} PRIVATE cxx_std_20)
    target_compile_definitions(${target} PRIVATE UNICODE _UNICODE NOMINMAX)
    set_target_properties(${target} PROPERTIES MSVC_RUNTIME_LIBRARY MultiThreaded)
    target_link_libraries(${target} PRIVATE delayimp uuid)
    foreach(dll user32 advapi32 shell32 ole32 oleaut32 shlwapi)
        target_link_libraries(${target} PRIVATE ${dll})
        target_link_options(${target} PRIVATE /DELAYLOAD:${dll}.dll)
    endforeach()
endforeach()
