# komaru_lottie

rlottie из https://github.com/desktop-app/rlottie, коммит cbfdcdd2830b4beba53e64e72c11cb0328a720a9, лицензия LGPL-2.1 (`rlottie/COPYING`, `rlottie/licenses`).

Изменено, чтобы испорченные файлы не роняли клиент:
- `lottieparser.cpp`, `GetString` отдаёт пустую строку вместо нулевого указателя.
- `lottiemodel.h`, значение после кадров, преобразование по умолчанию, слой без данных.
- `vbezier`, `vraster.cpp`, пределы глубины, координат и числа точек обводки.
