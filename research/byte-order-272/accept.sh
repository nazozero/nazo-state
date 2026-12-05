set -eu
id=$1
mkdir accept
cd accept
cp ../panel/*.py .
for f in meter hot paced base-server;do ln ../panel/$f .;done
ln ../panel/prior-server new-server
ln ../panel/prior-abi abi
sh ../panel-run.sh "$id"
