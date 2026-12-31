# The film of the first steps

Written for [Bloodshot](https://github.com/anomalyco/bloodshot) (bbced4e). Copy this folder to
`src/examples/studies/first_press` in a checkout of it, then:

    ./scripts/bloodshot build first_press
    ./target/first_press --scale 1 --shutter-samples 4 --no-verify --no-audio --crf 12 --render fall.mp4 --from 3s --to 8s

The other clips are `wait` (0s to 3s), `rest` (8s to 11s) and `hop` (11s to 12.2s). With `BLOODSHOT_SPP=30` a
frame takes about 3 seconds on an RTX 4070. `encode.sh <folder>` makes the files in `assets/first` from them.
Between 4.3 s and the end of `fall` the text comes up, so the key stays in the upper 57% of the picture.
