# O `movimento.exe` do motor: o gem-x.cpp e o SAM 3D Body do sam3d.cpp, com o ggml em Vulkan, num executável só.
# Usado por ferramentas/compilar-movimento.ps1. FONTE é a pasta do gem-x.cpp já no commit fixo e com o remendo.
cmake_minimum_required(VERSION 3.24)
project(movimento LANGUAGES C CXX)
set(FONTE "" CACHE PATH "a pasta do gem-x.cpp")
if(NOT EXISTS "${FONTE}/ggml/CMakeLists.txt" OR NOT EXISTS "${FONTE}/sam3d.cpp/src/body_model.cpp")
  message(FATAL_ERROR "FONTE precisa ser o gem-x.cpp com os submódulos")
endif()

# o C++ da Microsoft vai dentro: nada a instalar em quem usa
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(GGML_BACKEND_DL OFF CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(GGML_CCACHE OFF CACHE BOOL "" FORCE)
set(GGML_VULKAN ON CACHE BOOL "" FORCE)
set(GGML_CPU ON CACHE BOOL "" FORCE)
set(GGML_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
add_subdirectory("${FONTE}/ggml" ggml)

set(G "${FONTE}/src")
set(S "${FONTE}/sam3d.cpp/src")
add_executable(movimento main.cpp movimento.manifest
  ${G}/backend.cpp ${G}/gemx.cpp ${G}/inference.cpp ${G}/model.cpp ${G}/postprocess.cpp ${G}/vitpose.cpp
  ${G}/vitpose_api.cpp ${G}/yolox.cpp ${G}/yolox_api.cpp ${G}/soma_identity.cpp ${G}/skeleton.cpp ${G}/glb.cpp
  ${G}/preprocess.cpp ${G}/motion.cpp)
target_include_directories(movimento PRIVATE "${FONTE}/include" "${FONTE}/sam3d.cpp/include")
target_compile_definitions(movimento PRIVATE GEMX_BUILDING_LIBRARY GEMX_HAVE_GGML=1 SAM3D_BUILDING_LIBRARY)

# à parte: os dois projetos têm arquivos e nomes internos parecidos
add_library(corpo STATIC
  ${S}/body_crop.cpp ${S}/body_image.cpp ${S}/body_camera.cpp ${S}/body_model_api.cpp
  ${S}/neural.cpp ${S}/dino_block.cpp ${S}/dino_backbone.cpp ${S}/camera_encoder.cpp ${S}/body_decoder.cpp
  ${S}/body_prompt.cpp ${S}/body_condition.cpp ${S}/body_camera_head.cpp ${S}/body_feedback.cpp ${S}/body_pose.cpp
  ${S}/body_hand_frame.cpp ${S}/body_output.cpp ${S}/body_flow.cpp ${S}/mhr_skeleton.cpp ${S}/mhr_geometry.cpp
  ${S}/tensor_archive.cpp ${S}/body_branch_schema.cpp ${S}/neural_storage.cpp
  ${S}/body_pipeline.cpp ${S}/body_model.cpp ${S}/body_hand_crop.cpp ${S}/body_result.cpp)
target_include_directories(corpo PRIVATE "${FONTE}/sam3d.cpp/include" "${S}")
target_compile_definitions(corpo PRIVATE SAM3D_BUILDING_LIBRARY)

foreach(alvo movimento corpo)
  target_compile_features(${alvo} PRIVATE cxx_std_23)
  if(MSVC)
    # /fp:precise e sem contração (o padrão): a conta fica igual à de referência
    target_compile_options(${alvo} PRIVATE /utf-8 /EHsc /bigobj /D_USE_MATH_DEFINES /DNOMINMAX /D_CRT_SECURE_NO_WARNINGS)
  endif()
  target_link_libraries(${alvo} PRIVATE ggml::ggml)
endforeach()
target_link_libraries(movimento PRIVATE corpo)
