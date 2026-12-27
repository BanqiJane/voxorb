@echo off
start "" "%~dp0target\release\voxorb.exe" --seed 12345 --save "%~dp0saves\spherical-poles.json"
